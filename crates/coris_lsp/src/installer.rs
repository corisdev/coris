//! One installer for the whole process (`053` research R4): at most one
//! install per package at a time, each window told when it ends, and what
//! is known about each package on this machine.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

use crate::defs::{Package, Source};
use crate::install;

/// How often a download's progress is reported.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Where a found program comes from (data-model.md `Presence`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Installed by Coris in its data folder.
    Coris,
    /// Found on the login `PATH`.
    Path,
    /// Set in `lsp.servers.<name>.path`.
    Setting,
}

/// What Coris knows about a package on this machine (data-model.md
/// `Presence`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    Found {
        program: PathBuf,
        version: Option<String>,
        origin: Origin,
    },
    /// Install would fetch it; `runtime_missing` when only Node.js is
    /// missing.
    Missing { runtime_missing: bool },
    /// No release for this OS and architecture.
    NoBuild,
    /// gopls is built with the machine's Go, and there is none.
    NeedsGo,
}

/// What an install is doing (data-model.md `InstallState.step`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    DownloadingRuntime,
    Downloading,
    InstallingPackages,
}

/// One package's install (data-model.md `InstallState`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum InstallState {
    #[default]
    Idle,
    Running {
        step: Step,
        done: u64,
        total: u64,
    },
    Done {
        version: String,
    },
    Failed {
        reason: String,
    },
}

/// What every window hears (data-model.md `InstallEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallEvent {
    Progress(Package, InstallState),
    Installed(Package),
    Failed(Package, String),
    Removed(Package),
    Checked(Package, Presence),
}

/// Reports the progress of an install.
pub type Report<'a> = &'a (dyn Fn(Step, u64, u64) + Sync);

/// A test's install: the version it installed, or why not.
#[cfg(any(test, feature = "test-support"))]
pub type FakeInstall = Arc<dyn Fn(Package, Report) -> Result<String, String> + Send + Sync>;

/// How packages are installed.
#[derive(Clone)]
pub enum InstallSource {
    /// From their official sources (`contracts/install.md`).
    Real,
    /// A test's own install: given the package and a progress reporter,
    /// returns the version it installed. The installer stages and records
    /// it.
    #[cfg(any(test, feature = "test-support"))]
    Fake(FakeInstall),
}

struct Inner {
    data_dir: PathBuf,
    env: Vec<(OsString, OsString)>,
    source: InstallSource,
    presence: BTreeMap<Package, Presence>,
    checking: Vec<Package>,
    states: BTreeMap<Package, InstallState>,
    subscribers: Vec<UnboundedSender<InstallEvent>>,
}

impl Inner {
    fn send(&mut self, event: InstallEvent) {
        self.subscribers
            .retain(|s| s.unbounded_send(event.clone()).is_ok());
    }
}

/// Shared by every window; cloning shares it.
#[derive(Clone)]
pub struct Installer {
    inner: Arc<Mutex<Inner>>,
}

impl Installer {
    /// Removes what an install left when Coris quit during it.
    pub fn new(data_dir: PathBuf, env: Vec<(OsString, OsString)>, source: InstallSource) -> Self {
        install::remove_part_folders(&data_dir);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                data_dir,
                env,
                source,
                presence: BTreeMap::new(),
                checking: Vec::new(),
                states: BTreeMap::new(),
                subscribers: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().expect("installer lock")
    }

    /// The login environment, once read; known presences are checked again.
    pub fn set_env(&self, env: Vec<(OsString, OsString)>) {
        let mut inner = self.lock();
        inner.env = env;
        inner.presence.clear();
    }

    pub fn data_dir(&self) -> PathBuf {
        self.lock().data_dir.clone()
    }

    /// The environment installs and checks run with.
    pub fn env(&self) -> Vec<(OsString, OsString)> {
        self.lock().env.clone()
    }

    pub fn subscribe(&self) -> UnboundedReceiver<InstallEvent> {
        let (sender, receiver) = unbounded();
        self.lock().subscribers.push(sender);
        receiver
    }

    /// The last check's answer, if any since the last change.
    pub fn presence(&self, package: Package) -> Option<Presence> {
        self.lock().presence.get(&package).cloned()
    }

    pub fn state(&self, package: Package) -> InstallState {
        self.lock()
            .states
            .get(&package)
            .cloned()
            .unwrap_or_default()
    }

    pub fn is_installing(&self, package: Package) -> bool {
        matches!(self.state(package), InstallState::Running { .. })
    }

    /// Finds out, on a thread, whether `package` is on the machine; the
    /// answer comes as [`InstallEvent::Checked`]. Opening a file never
    /// waits for it (FR-009).
    pub fn check(&self, package: Package) {
        let (data_dir, env) = {
            let mut inner = self.lock();
            if inner.presence.contains_key(&package) || inner.checking.contains(&package) {
                return;
            }
            inner.checking.push(package);
            (inner.data_dir.clone(), inner.env.clone())
        };
        let this = self.clone();
        std::thread::Builder::new()
            .name(format!("coris-lsp-check-{}", package.name()))
            .spawn(move || {
                let found = presence(package, &env, &data_dir);
                let mut inner = this.lock();
                inner.checking.retain(|p| *p != package);
                inner.presence.insert(package, found.clone());
                inner.send(InstallEvent::Checked(package, found));
            })
            .expect("spawn a language server check thread");
    }

    /// Answers with [`InstallEvent::Checked`]: at once when the presence
    /// is known, else after a [`check`](Self::check).
    pub fn ask(&self, package: Package) {
        let mut inner = self.lock();
        if let Some(found) = inner.presence.get(&package).cloned() {
            inner.send(InstallEvent::Checked(package, found));
            return;
        }
        drop(inner);
        self.check(package);
    }

    /// Installs `package` once for the machine (Install, Retry). A second
    /// call while it runs joins it (FR-008).
    pub fn install(&self, package: Package) {
        let (data_dir, env, source) = {
            let mut inner = self.lock();
            if matches!(
                inner.states.get(&package),
                Some(InstallState::Running { .. })
            ) {
                return;
            }
            let state = InstallState::Running {
                step: Step::Downloading,
                done: 0,
                total: 0,
            };
            inner.states.insert(package, state.clone());
            inner.send(InstallEvent::Progress(package, state));
            (
                inner.data_dir.clone(),
                inner.env.clone(),
                inner.source.clone(),
            )
        };
        let this = self.clone();
        std::thread::Builder::new()
            .name(format!("coris-lsp-install-{}", package.name()))
            .spawn(move || {
                let report = |step: Step, done: u64, total: u64| {
                    let state = InstallState::Running { step, done, total };
                    let mut inner = this.lock();
                    inner.states.insert(package, state.clone());
                    inner.send(InstallEvent::Progress(package, state));
                };
                let result = run(&source, package, &data_dir, &env, &report);
                let mut inner = this.lock();
                inner.presence.remove(&package);
                match result {
                    Ok(version) => {
                        inner.states.insert(package, InstallState::Done { version });
                        inner.send(InstallEvent::Installed(package));
                    }
                    Err(reason) => {
                        inner.states.insert(
                            package,
                            InstallState::Failed {
                                reason: reason.clone(),
                            },
                        );
                        inner.send(InstallEvent::Failed(package, reason));
                    }
                }
            })
            .expect("spawn a language server install thread");
    }

    /// Deletes Coris's copy of `package`; every window stops its servers
    /// on [`InstallEvent::Removed`] (US4 s2).
    pub fn uninstall(&self, package: Package) -> Result<(), String> {
        let mut inner = self.lock();
        if matches!(
            inner.states.get(&package),
            Some(InstallState::Running { .. })
        ) {
            return Err(format!("{} is being installed", package.label()));
        }
        install::uninstall(&inner.data_dir, package)?;
        inner.presence.remove(&package);
        inner.states.remove(&package);
        inner.send(InstallEvent::Removed(package));
        Ok(())
    }
}

/// Whether `package` is on the machine: on `PATH`, else Coris's copy,
/// else why Install cannot or would fetch it.
fn presence(package: Package, env: &[(OsString, OsString)], data_dir: &Path) -> Presence {
    let server = package.servers()[0];
    let command = server.npm_bin().map_or(server.name(), |(_, bin)| bin);
    if let Some(program) = install::find_on_path(command, env)
        && (!matches!(package.source(), Source::GitHub) || install::answers_version(&program, env))
    {
        return Presence::Found {
            program,
            version: None,
            origin: Origin::Path,
        };
    }
    let runtime_missing = package.needs_node() && install::node::find(env, data_dir).is_none();
    if let Some((version, dir)) = install::installed(data_dir, package)
        && !runtime_missing
    {
        return Presence::Found {
            program: dir,
            version: Some(version),
            origin: Origin::Coris,
        };
    }
    match package.source() {
        Source::GitHub if install::github::target().is_none() => Presence::NoBuild,
        Source::Npm(_) if runtime_missing && install::node::release().is_err() => Presence::NoBuild,
        Source::Go(_) if install::go::find_go(env).is_none() => Presence::NeedsGo,
        _ => Presence::Missing { runtime_missing },
    }
}

/// Runs one install; the version installed, or why not.
fn run(
    source: &InstallSource,
    package: Package,
    data_dir: &Path,
    env: &[(OsString, OsString)],
    report: Report,
) -> Result<String, String> {
    match source {
        #[cfg(any(test, feature = "test-support"))]
        InstallSource::Fake(install_fake) => {
            let version = install_fake(package, report)?;
            let staging = install::staging_dir(data_dir, package, &version);
            std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
            install::finish(
                &staging,
                &install::Record {
                    package: package.name().into(),
                    version: version.clone(),
                    ..Default::default()
                },
            )?;
            Ok(version)
        }
        InstallSource::Real => match package.source() {
            Source::GitHub => install_github(package, data_dir, report),
            Source::Npm(names) => install_npm(package, names[0], data_dir, env, report)
                .map_err(|e| format!("could not install {}: {e}", package.name())),
            Source::Go(_) => install_go(data_dir, env, report)
                .map_err(|e| format!("could not install gopls: {e}")),
        },
    }
}

/// Runs `work` while reporting `progress()` every 250 ms as `step`.
fn with_progress<T>(
    step: Step,
    progress: impl Fn() -> (u64, u64) + Sync,
    report: Report,
    work: impl FnOnce() -> T,
) -> T {
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(PROGRESS_EVERY);
                let (got, total) = progress();
                report(step, got, total);
            }
        });
        let result = work();
        done.store(true, Ordering::Relaxed);
        result
    })
}

/// A GitHub `.gz` with its progress every 250 ms.
fn install_github(package: Package, data_dir: &Path, report: Report) -> Result<String, String> {
    let release = install::github::latest(package)?;
    report(Step::Downloading, 0, release.size);
    with_progress(
        Step::Downloading,
        || install::github::download_progress(data_dir, package, &release),
        report,
        || install::github::install(data_dir, package, &release),
    )
    .map(|_| release.version)
    .map_err(|e| format!("could not download {}: {e}", package.name()))
}

/// An npm package, after Coris's Node.js when the machine has none.
fn install_npm(
    package: Package,
    name: &str,
    data_dir: &Path,
    env: &[(OsString, OsString)],
    report: Report,
) -> Result<String, String> {
    let runtime = match install::node::find(env, data_dir) {
        Some(runtime) => runtime,
        None => {
            let release = install::node::release()?;
            report(Step::DownloadingRuntime, 0, release.size);
            with_progress(
                Step::DownloadingRuntime,
                || install::node::download_progress(data_dir, &release),
                report,
                || install::node::install(data_dir, &release),
            )?;
            install::node::find(env, data_dir).ok_or("Node.js did not start")?
        }
    };
    report(Step::InstallingPackages, 0, 0);
    let version = install::npm_latest(data_dir, package, &runtime, env, name)?;
    install::install_npm(data_dir, package, &runtime, env, &version)?;
    Ok(version)
}

/// gopls, built with the machine's Go.
fn install_go(
    data_dir: &Path,
    env: &[(OsString, OsString)],
    report: Report,
) -> Result<String, String> {
    let go = install::go::find_go(env).ok_or("Go is not installed")?;
    report(Step::InstallingPackages, 0, 0);
    let dir = install::tool_dir(data_dir, Package::Gopls)?;
    let version = install::go::latest(&go, env, &dir)?;
    install::install_go(data_dir, &go, env, &version)?;
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    fn wait_for(
        events: &mut UnboundedReceiver<InstallEvent>,
        what: &str,
        done: impl Fn(&InstallEvent) -> bool,
    ) -> InstallEvent {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            match events.try_recv() {
                Ok(event) if done(&event) => return event,
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    fn installer(
        data: &Path,
        fake: impl Fn(Package, Report) -> Result<String, String> + Send + Sync + 'static,
    ) -> Installer {
        Installer::new(
            data.to_path_buf(),
            Vec::new(),
            InstallSource::Fake(Arc::new(fake)),
        )
    }

    #[test]
    fn one_install_per_package_and_every_window_hears_it() {
        let dir = tempfile::tempdir().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let installer = installer(dir.path(), move |_, report| {
            counted.fetch_add(1, Ordering::SeqCst);
            report(Step::Downloading, 5, 10);
            std::thread::sleep(Duration::from_millis(100));
            Ok("1.0.0".into())
        });
        let mut first = installer.subscribe();
        let mut second = installer.subscribe();
        let other = installer.clone();
        let joined = std::thread::spawn(move || other.install(Package::Pyright));
        installer.install(Package::Pyright);
        joined.join().unwrap();
        assert!(installer.is_installing(Package::Pyright));
        wait_for(&mut first, "installed", |e| {
            *e == InstallEvent::Installed(Package::Pyright)
        });
        wait_for(&mut second, "installed", |e| {
            *e == InstallEvent::Installed(Package::Pyright)
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            installer.state(Package::Pyright),
            InstallState::Done {
                version: "1.0.0".into()
            }
        );
        assert!(install::installed(dir.path(), Package::Pyright).is_some());
    }

    #[test]
    fn a_failure_leaves_nothing_and_retry_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let tries = Arc::new(AtomicUsize::new(0));
        let counted = tries.clone();
        let installer = installer(dir.path(), move |_, _| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                Err("offline".into())
            } else {
                Ok("2.0.0".into())
            }
        });
        let mut events = installer.subscribe();
        installer.install(Package::Yaml);
        wait_for(&mut events, "failed", |e| {
            *e == InstallEvent::Failed(Package::Yaml, "offline".into())
        });
        assert!(!install::package_dir(dir.path(), Package::Yaml).exists());
        installer.install(Package::Yaml);
        wait_for(&mut events, "installed", |e| {
            *e == InstallEvent::Installed(Package::Yaml)
        });
    }

    #[test]
    fn presence_follows_installs_and_uninstalls() {
        let dir = tempfile::tempdir().unwrap();
        let installer = installer(dir.path(), |_, _| Ok("1.0.0".into()));
        let mut events = installer.subscribe();
        installer.check(Package::Taplo);
        wait_for(&mut events, "checked", |e| {
            matches!(e, InstallEvent::Checked(Package::Taplo, _))
        });
        assert_eq!(
            installer.presence(Package::Taplo),
            Some(Presence::Missing {
                runtime_missing: false
            })
        );
        installer.install(Package::Taplo);
        wait_for(&mut events, "installed", |e| {
            *e == InstallEvent::Installed(Package::Taplo)
        });
        assert_eq!(installer.presence(Package::Taplo), None, "checked again");
        installer.check(Package::Taplo);
        wait_for(&mut events, "checked", |e| {
            matches!(e, InstallEvent::Checked(Package::Taplo, _))
        });
        assert!(matches!(
            installer.presence(Package::Taplo),
            Some(Presence::Found {
                origin: Origin::Coris,
                ..
            })
        ));

        installer.uninstall(Package::Taplo).unwrap();
        wait_for(&mut events, "removed", |e| {
            *e == InstallEvent::Removed(Package::Taplo)
        });
        assert!(!install::package_dir(dir.path(), Package::Taplo).exists());
        assert_eq!(installer.presence(Package::Taplo), None);
    }

    #[test]
    fn asking_answers_at_once_when_known() {
        let dir = tempfile::tempdir().unwrap();
        let installer = installer(dir.path(), |_, _| Ok("1.0.0".into()));
        let mut events = installer.subscribe();
        installer.ask(Package::Yaml);
        wait_for(&mut events, "checked", |e| {
            matches!(e, InstallEvent::Checked(Package::Yaml, _))
        });
        installer.ask(Package::Yaml);
        assert!(matches!(
            events.try_recv(),
            Ok(InstallEvent::Checked(Package::Yaml, _))
        ));
    }

    #[test]
    fn go_is_needed_for_gopls() {
        let dir = tempfile::tempdir().unwrap();
        let installer = installer(dir.path(), |_, _| Ok("1.0.0".into()));
        let mut events = installer.subscribe();
        installer.check(Package::Gopls);
        wait_for(&mut events, "checked", |e| {
            *e == InstallEvent::Checked(Package::Gopls, Presence::NeedsGo)
        });
    }

    #[test]
    fn leftovers_of_a_quit_install_go_at_start() {
        let dir = tempfile::tempdir().unwrap();
        let part = install::staging_dir(dir.path(), Package::Yaml, "1.0.0");
        std::fs::create_dir_all(&part).unwrap();
        let _ = installer(dir.path(), |_, _| Ok("1.0.0".into()));
        assert!(!part.exists());
    }
}

/// Installs with fake `node`, `npm` and `go` on `PATH`, from end to end:
/// the install, then the command line each server starts with.
#[cfg(all(test, unix))]
mod real_tests {
    use super::*;
    use crate::defs::BuiltIn;
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Instant;

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// `bin` holds fake tools; npm gives the version in `bin/version`.
    fn tools(bin: &Path, with_go: bool) {
        std::fs::create_dir_all(bin).unwrap();
        std::fs::write(bin.join("version"), "1.0.0").unwrap();
        script(&bin.join("node"), "echo v22.1.0");
        let bins = [
            "typescript-language-server",
            "pyright-langserver",
            "vscode-json-language-server",
            "vscode-html-language-server",
            "vscode-css-language-server",
            "yaml-language-server",
        ]
        .map(|b| format!(r#""{b}":"cli.js""#))
        .join(",");
        script(
            &bin.join("npm"),
            &format!(
                r#"read version < {version}
if [ "$1" = view ]; then echo "$version"; exit 0; fi
for spec in "$@"; do
  case "$spec" in -*|install) continue;; esac
  [ -d "$spec" ] && continue
  name="${{spec%@*}}"
  /bin/mkdir -p "node_modules/$name"
  echo '{{"version":"'$version'","bin":{{{bins}}}}}' > "node_modules/$name/package.json"
  echo '//' > "node_modules/$name/cli.js"
done"#,
                version = bin.join("version").display()
            ),
        );
        if with_go {
            script(
                &bin.join("go"),
                r#"case "$1" in
  version) echo go1.25 ;;
  list) echo '{"Version":"v0.20.0"}' ;;
  install) echo bin > "$GOBIN/gopls"; /bin/chmod +x "$GOBIN/gopls" ;;
esac"#,
            );
        }
    }

    fn env(bin: &Path) -> Vec<(OsString, OsString)> {
        vec![("PATH".into(), bin.as_os_str().to_owned())]
    }

    fn install_and_wait(installer: &Installer, package: Package) -> InstallEvent {
        let mut events = installer.subscribe();
        installer.install(package);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            assert!(Instant::now() < deadline, "{package:?} never ended");
            match events.try_recv() {
                Ok(event @ (InstallEvent::Installed(_) | InstallEvent::Failed(..))) => {
                    return event;
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    #[test]
    fn each_npm_and_go_server_installs_and_starts_from_corises_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, data) = (dir.path().join("bin"), dir.path().join("data"));
        tools(&bin, true);
        let env = env(&bin);
        let installer = Installer::new(data.clone(), env.clone(), InstallSource::Real);
        for package in [
            Package::TypeScript,
            Package::Pyright,
            Package::VscodeLangservers,
            Package::Yaml,
            Package::Gopls,
        ] {
            assert_eq!(
                install_and_wait(&installer, package),
                InstallEvent::Installed(package)
            );
        }

        for kind in [
            BuiltIn::TypeScript,
            BuiltIn::Pyright,
            BuiltIn::Json,
            BuiltIn::Html,
            BuiltIn::Css,
            BuiltIn::Yaml,
        ] {
            let (npm_package, _) = kind.npm_bin().unwrap();
            let folder = data.join("lsp").join(kind.package().name()).join("1.0.0");
            let launch = install::launch(kind, None, &env, &data).unwrap();
            assert_eq!(launch.program, bin.join("node"), "{kind:?}");
            let script = folder.join("node_modules").join(npm_package).join("cli.js");
            assert_eq!(launch.args, vec![script.into_os_string()], "{kind:?}");
            assert_eq!(launch.version.as_deref(), Some("1.0.0"));
            let record = install::record(&folder).unwrap();
            assert_eq!(record.runtime.as_deref(), Some("machine"));
            assert!(record.packages.contains_key(npm_package));
        }
        let ts = install::launch(BuiltIn::TypeScript, None, &env, &data).unwrap();
        let lib = data.join("lsp/typescript/1.0.0/node_modules/typescript/lib");
        assert_eq!(
            ts.init_options.unwrap()["tsserver"]["path"],
            lib.to_string_lossy().as_ref()
        );
        // JSON, HTML and CSS share one folder.
        let shared: Vec<_> = std::fs::read_dir(data.join("lsp/vscode-langservers"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(shared, vec![OsString::from("1.0.0")]);

        let gopls = install::launch(BuiltIn::Gopls, None, &env, &data).unwrap();
        assert_eq!(gopls.program, data.join("lsp/gopls/v0.20.0/gopls"));
        assert!(gopls.args.is_empty() && gopls.init_options.is_none());
    }

    #[test]
    fn presence_names_what_install_needs() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, data) = (dir.path().join("bin"), dir.path().join("data"));
        std::fs::create_dir_all(&bin).unwrap();
        let env = env(&bin);
        assert_eq!(presence(Package::Gopls, &env, &data), Presence::NeedsGo);
        if install::node::release().is_ok() {
            assert_eq!(
                presence(Package::Pyright, &env, &data),
                Presence::Missing {
                    runtime_missing: true
                }
            );
        }
        tools(&bin, true);
        assert_eq!(
            presence(Package::Pyright, &env, &data),
            Presence::Missing {
                runtime_missing: false
            }
        );
        assert_eq!(
            presence(Package::Gopls, &env, &data),
            Presence::Missing {
                runtime_missing: false
            }
        );
        // A server on PATH by its npm program name.
        script(&bin.join("pyright-langserver"), "exit 0");
        assert!(matches!(
            presence(Package::Pyright, &env, &data),
            Presence::Found {
                origin: Origin::Path,
                ..
            }
        ));
    }

    #[test]
    fn a_coris_npm_copy_without_node_needs_the_runtime_again() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, data) = (dir.path().join("bin"), dir.path().join("data"));
        tools(&bin, false);
        let env = env(&bin);
        let installer = Installer::new(data.clone(), env.clone(), InstallSource::Real);
        install_and_wait(&installer, Package::Yaml);
        assert!(matches!(
            presence(Package::Yaml, &env, &data),
            Presence::Found {
                origin: Origin::Coris,
                ..
            }
        ));
        std::fs::remove_file(bin.join("node")).unwrap();
        assert!(install::launch(BuiltIn::Yaml, None, &env, &data).is_err());
        if install::node::release().is_ok() {
            assert_eq!(
                presence(Package::Yaml, &env, &data),
                Presence::Missing {
                    runtime_missing: true
                }
            );
        }
    }

    #[test]
    fn updates_install_a_newer_npm_and_go_version() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, data) = (dir.path().join("bin"), dir.path().join("data"));
        tools(&bin, true);
        let env = env(&bin);
        let installer = Installer::new(data.clone(), env.clone(), InstallSource::Real);
        install_and_wait(&installer, Package::Pyright);
        std::fs::write(bin.join("version"), "1.1.0").unwrap();
        install::update(&data, Package::Pyright, "1.0.0", &env).unwrap();
        assert_eq!(
            install::installed(&data, Package::Pyright).unwrap().0,
            "1.1.0"
        );
        install::update(&data, Package::Gopls, "v0.19.0", &env).unwrap();
        assert_eq!(
            install::installed(&data, Package::Gopls).unwrap().0,
            "v0.20.0"
        );
        // Without Go, nothing is checked.
        assert!(install::update(&data, Package::Gopls, "v0.1.0", &[]).is_ok());
    }

    #[test]
    fn a_failing_npm_fails_the_install_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, data) = (dir.path().join("bin"), dir.path().join("data"));
        tools(&bin, false);
        script(
            &bin.join("npm"),
            r#"if [ "$1" = view ]; then echo 1.0.0; exit 0; fi
echo 'npm ERR! network offline' >&2; exit 1"#,
        );
        let installer = Installer::new(data.clone(), env(&bin), InstallSource::Real);
        assert_eq!(
            install_and_wait(&installer, Package::Yaml),
            InstallEvent::Failed(
                Package::Yaml,
                "could not install yaml: npm ERR! network offline".into()
            )
        );
        assert!(install::installed(&data, Package::Yaml).is_none());
        assert!(!data.join("lsp/yaml/1.0.0.part").exists());
    }
}
