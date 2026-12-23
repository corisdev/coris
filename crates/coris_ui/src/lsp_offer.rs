//! The offer to install a file's language server (`053`): one installer
//! for the process, and in each window the notification that suggests,
//! installs and reports (`contracts/ui.md`). The rules live in
//! `coris_lsp::offer`; this module shows them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_lsp::defs::{Package, definitions};
use coris_lsp::installer::{InstallEvent, InstallSource, InstallState, Installer, Presence, Step};
use coris_lsp::offer::{Offer, offer_for};
use futures::StreamExt as _;
use gpui_kit::{App, Context, Global, Window};

use crate::Shell;
use crate::toast::{self, Toast};

/// How long "<Language> installed" shows when nothing is left to do.
const INSTALLED_LIFE: Duration = Duration::from_secs(3);

/// The installer every window shares, and the offers of this run
/// (data-model.md, Closed offers).
pub(crate) struct LspInstalls {
    pub(crate) installer: Installer,
    /// Closed by the user: not offered again until Coris quits.
    pub(crate) closed: BTreeSet<Package>,
    /// Offered in some window now: not offered in another.
    shown: BTreeSet<Package>,
    /// Offers are made. Tests turn them on for themselves only.
    offers: bool,
}

impl Global for LspInstalls {}

/// The process's installs, made on first use.
pub(crate) fn installs(cx: &mut App) -> &mut LspInstalls {
    if !cx.has_global::<LspInstalls>() {
        #[cfg(not(test))]
        let (dir, offers) = (coris_workspace::user_data_dir(), true);
        #[cfg(test)]
        let (dir, offers) = (
            std::env::temp_dir().join(format!("coris-ui-tests-{}", std::process::id())),
            false,
        );
        cx.set_global(LspInstalls {
            installer: Installer::new(dir, Vec::new(), InstallSource::Real),
            closed: BTreeSet::new(),
            shown: BTreeSet::new(),
            offers,
        });
    }
    cx.global_mut::<LspInstalls>()
}

/// An offer this window shows: the language it names and the folder of
/// the file that asked.
#[derive(Clone, Debug)]
pub(crate) struct OfferToast {
    pub(crate) language: String,
    pub(crate) folder: Option<PathBuf>,
}

fn key(package: Package) -> String {
    format!("lsp-offer-{}", package.name())
}

pub(crate) fn megabytes(bytes: u64) -> String {
    format!("{}", bytes.div_ceil(1_000_000))
}

/// The second line while installing.
fn step_text(state: &InstallState) -> Option<String> {
    let InstallState::Running { step, done, total } = state else {
        return None;
    };
    let size =
        (*total > 0).then(|| format!(" \u{b7} {} of {} MB", megabytes(*done), megabytes(*total)));
    Some(match step {
        Step::DownloadingRuntime => format!("Downloading Node.js{}", size.unwrap_or_default()),
        Step::Downloading => format!("Downloading{}", size.unwrap_or_default()),
        Step::InstallingPackages => "Installing packages\u{2026}".into(),
    })
}

impl Shell {
    /// Hears the installer in this window; again when a test replaces it.
    pub(crate) fn listen_installs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut events = installs(cx).installer.subscribe();
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        this.on_install_event(event, window, cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_install_event(
        &mut self,
        event: InstallEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InstallEvent::Checked(package, _) => self.lsp_offer_package(package, window, cx),
            InstallEvent::Progress(package, state) => {
                if let Some(offer) = self.lsp.read(cx).offers.get(&package).cloned() {
                    self.show_installing(package, &offer, &state, window, cx);
                }
            }
            InstallEvent::Installed(package) => {
                self.lsp.update(cx, |lsp, cx| {
                    lsp.registry.installed(package);
                    cx.notify();
                });
                self.lsp_installed(package, window, cx);
                self.lsp_read_inventory(cx);
            }
            InstallEvent::Failed(package, reason) => {
                self.lsp_install_failed(package, reason, window, cx)
            }
            InstallEvent::Removed(package) => {
                // Opening a matching file offers it again (US4 s2).
                installs(cx).shown.remove(&package);
                self.lsp.update(cx, |lsp, cx| {
                    lsp.registry.removed(package);
                    cx.notify();
                });
                self.lsp_read_inventory(cx);
            }
        }
    }

    /// The offer for `path`, by `coris_lsp::offer`'s rules.
    fn lsp_offer_for(&mut self, path: &Path, cx: &mut Context<Self>) -> Offer {
        let folder = self
            .lsp
            .read(cx)
            .registry
            .folder_of(path)
            .map(Path::to_path_buf);
        let settings = self.settings.resolve(folder.as_deref()).lsp;
        let (defs, _) = definitions(&settings);
        let installs = installs(cx);
        let installer = installs.installer.clone();
        offer_for(
            path,
            &defs,
            &settings,
            |p| installer.presence(p),
            &installs.closed,
            |p| installer.is_installing(p),
        )
    }

    /// Files just opened: their packages are checked off the foreground,
    /// and the answer may show the offer (FR-002, FR-009).
    pub(crate) fn lsp_ask_offers(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if !installs(cx).offers {
            return;
        }
        let mut asked = BTreeSet::new();
        for path in paths {
            let package = match self.lsp_offer_for(path, cx) {
                Offer::Check(package) | Offer::Install { package, .. } => package,
                Offer::NeedsGo => Package::Gopls,
                Offer::None | Offer::NoBuild => continue,
            };
            if asked.insert(package) {
                installs(cx).installer.ask(package);
            }
        }
    }

    /// The installer answered about `package`: the first open file of it
    /// in this window brings the offer, once for the process.
    fn lsp_offer_package(&mut self, package: Package, window: &mut Window, cx: &mut Context<Self>) {
        if !installs(cx).offers || installs(cx).shown.contains(&package) {
            return;
        }
        let open: Vec<PathBuf> = self.lsp.read(cx).open.iter().cloned().collect();
        for path in open {
            let folder = self
                .lsp
                .read(cx)
                .registry
                .folder_of(&path)
                .map(Path::to_path_buf);
            match self.lsp_offer_for(&path, cx) {
                Offer::Install {
                    package: p,
                    language,
                } if p == package => {
                    self.show_offer(package, OfferToast { language, folder }, window, cx);
                    return;
                }
                Offer::NeedsGo if package == Package::Gopls => {
                    self.show_needs_go(window, cx);
                    return;
                }
                _ => {}
            }
        }
    }

    fn remember_offer(&mut self, package: Package, offer: OfferToast, cx: &mut Context<Self>) {
        installs(cx).shown.insert(package);
        self.lsp.update(cx, |lsp, _| {
            lsp.offers.insert(package, offer);
        });
    }

    /// Forgets the offer of `package` in this window; closed by the user,
    /// it is not offered again this run.
    fn forget_offer(&mut self, package: Package, closed: bool, cx: &mut Context<Self>) {
        let installs = installs(cx);
        installs.shown.remove(&package);
        if closed {
            installs.closed.insert(package);
        }
        self.lsp.update(cx, |lsp, _| {
            lsp.offers.remove(&package);
        });
    }

    /// A handler running `f` on this shell.
    fn on_shell(
        &self,
        cx: &mut Context<Self>,
        f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) -> toast::Handler {
        let shell = cx.entity().downgrade();
        Rc::new(move |window, cx| {
            shell.update(cx, |this, cx| f(this, window, cx)).ok();
        })
    }

    /// "<Language> language support is not installed…" with Install.
    pub(crate) fn show_offer(
        &mut self,
        package: Package,
        offer: OfferToast,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = format!(
            "{} language support is not installed. Install it to get errors, hover and completion?",
            offer.language
        );
        let install = self.on_shell(cx, move |this, window, cx| {
            this.lsp_install(package, window, cx)
        });
        let close = self.on_shell(cx, move |this, _, cx| this.forget_offer(package, true, cx));
        self.remember_offer(package, offer, cx);
        toast::show(
            Toast::note(text)
                .key(key(package))
                .stay()
                .action("Install", install)
                .on_dismiss(close),
            window,
            cx,
        );
    }

    fn show_needs_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let close = self.on_shell(cx, |this, _, cx| {
            this.forget_offer(Package::Gopls, true, cx)
        });
        self.remember_offer(
            Package::Gopls,
            OfferToast {
                language: "Go".into(),
                folder: None,
            },
            cx,
        );
        toast::show(
            Toast::note("Go language support needs Go. Install Go, then reopen the file.")
                .key(key(Package::Gopls))
                .stay()
                .on_dismiss(close),
            window,
            cx,
        );
    }

    /// Install or Retry: one install for the process, shown here.
    pub(crate) fn lsp_install(
        &mut self,
        package: Package,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        installs(cx).closed.remove(&package);
        let offer = self
            .lsp
            .read(cx)
            .offers
            .get(&package)
            .cloned()
            .unwrap_or(OfferToast {
                language: package.label().into(),
                folder: None,
            });
        self.remember_offer(package, offer.clone(), cx);
        let installer = installs(cx).installer.clone();
        installer.install(package);
        let state = installer.state(package);
        self.show_installing(package, &offer, &state, window, cx);
    }

    fn show_installing(
        &mut self,
        package: Package,
        offer: &OfferToast,
        state: &InstallState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(state, InstallState::Running { .. }) {
            return;
        }
        let mut toast = Toast::note(format!("Installing {}\u{2026}", offer.language))
            .key(key(package))
            .stay();
        if let Some(detail) = step_text(state) {
            toast = toast.detail(detail);
        }
        toast::show(toast, window, cx);
    }

    /// "<Language> installed": gone after 3 s when the folder runs it, or
    /// with Start for <folder> when it is off (US1 s3–s4).
    fn lsp_installed(&mut self, package: Package, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.lsp.read(cx).offers.get(&package).cloned() else {
            return;
        };
        self.forget_offer(package, false, cx);
        let text = format!("{} installed", offer.language);
        let off = offer
            .folder
            .clone()
            .filter(|root| !self.lsp_folder_on(root, cx));
        let toast = match off {
            None => Toast::done(text).key(key(package)).life(INSTALLED_LIFE),
            Some(root) => {
                let name = self
                    .workspace
                    .projects
                    .iter()
                    .find(|p| p.root == root)
                    .map_or_else(|| root.display().to_string(), |p| p.name.clone());
                let start = self.on_shell(cx, move |this, window, cx| {
                    this.set_lsp_enabled(root.clone(), true, window, cx)
                });
                Toast::done(text)
                    .key(key(package))
                    .stay()
                    .action(format!("Start for {name}"), start)
            }
        };
        toast::show(toast, window, cx);
    }

    /// "Couldn't install <Language>" with the reason and Retry (US1 s5).
    fn lsp_install_failed(
        &mut self,
        package: Package,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self.lsp.read(cx).offers.get(&package).cloned() else {
            return;
        };
        let retry = self.on_shell(cx, move |this, window, cx| {
            this.lsp_install(package, window, cx)
        });
        let close = self.on_shell(cx, move |this, _, cx| this.forget_offer(package, false, cx));
        toast::show(
            Toast::error(format!("Couldn't install {}", offer.language))
                .detail(reason)
                .key(key(package))
                .action("Retry", retry)
                .on_dismiss(close),
            window,
            cx,
        );
    }
}

/// What a menu row for a missing server offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    Install,
    Settings,
}

/// A status bar menu row for a known language of a folder that is not on
/// the machine (`contracts/ui.md`, FR-011).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InstallRow {
    pub(crate) package: Package,
    pub(crate) language: String,
    pub(crate) text: String,
    pub(crate) action: Option<RowAction>,
}

impl Shell {
    /// Checks, off the foreground, the packages of every folder's
    /// languages, for the menu's rows.
    pub(crate) fn lsp_check_folder_packages(&mut self, cx: &mut Context<Self>) {
        let packages: BTreeSet<Package> = self
            .lsp
            .read(cx)
            .languages
            .values()
            .flat_map(|langs| langs.keys())
            .filter_map(|name| coris_lsp::defs::BuiltIn::from_name(name))
            .map(|b| b.package())
            .collect();
        let installer = installs(cx).installer.clone();
        for package in packages {
            installer.check(package);
        }
    }

    /// The rows of `root`'s known languages whose package is missing,
    /// being installed, or cannot be installed here.
    pub(crate) fn lsp_install_rows(&self, root: &Path, cx: &App) -> Vec<InstallRow> {
        let Some(installs) = cx.try_global::<LspInstalls>() else {
            return Vec::new();
        };
        let lsp = self.lsp.read(cx);
        let Some(langs) = lsp.languages.get(root) else {
            return Vec::new();
        };
        let settings = self.settings.resolve(Some(root)).lsp;
        let mut rows: Vec<InstallRow> = Vec::new();
        for name in langs.keys() {
            let Some(kind) = coris_lsp::defs::BuiltIn::from_name(name) else {
                continue;
            };
            let package = kind.package();
            if rows.iter().any(|r| r.package == package)
                || settings
                    .servers
                    .get(name)
                    .is_some_and(|s| !s.enabled || s.path.is_some())
            {
                continue;
            }
            let language = kind.language().to_owned();
            let row = |text: String, action| InstallRow {
                package,
                language: language.clone(),
                text,
                action,
            };
            let row = if installs.installer.is_installing(package) {
                row(format!("Installing {language}\u{2026}"), None)
            } else {
                match installs.installer.presence(package) {
                    Some(Presence::Missing { .. }) if settings.auto_download => row(
                        format!("{language} not installed"),
                        Some(RowAction::Install),
                    ),
                    Some(Presence::Missing { .. }) => row(
                        format!("{name} is not installed"),
                        Some(RowAction::Settings),
                    ),
                    Some(Presence::NeedsGo) => row("Go needs the Go toolchain".into(), None),
                    Some(Presence::NoBuild) => {
                        row(format!("{language} has no build for this system"), None)
                    }
                    Some(Presence::Found { .. }) | None => continue,
                }
            };
            rows.push(row);
        }
        rows
    }

    /// The menu's Install: the offer again, even if it was closed (US1 s6).
    pub(crate) fn lsp_reoffer(
        &mut self,
        row: &InstallRow,
        root: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let installs = installs(cx);
        installs.closed.remove(&row.package);
        installs.shown.remove(&row.package);
        self.show_offer(
            row.package,
            OfferToast {
                language: row.language.clone(),
                folder: Some(root),
            },
            window,
            cx,
        );
    }
}

impl Shell {
    /// Start or Restart in the status bar menu for servers that are not
    /// installed (`server`, or every server of `root`): their offer, even
    /// if it was closed, or why Go cannot be installed. Whether one shows.
    pub(crate) fn lsp_offer_missing(
        &mut self,
        root: &Path,
        server: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let package = server.and_then(coris_lsp::defs::BuiltIn::from_name);
        let mut offered = false;
        for row in self.lsp_install_rows(root, cx) {
            if package.is_some_and(|kind| kind.package() != row.package) {
                continue;
            }
            match row.action {
                Some(RowAction::Install) => self.lsp_reoffer(&row, root.to_path_buf(), window, cx),
                None if row.package == Package::Gopls
                    && installs(cx).installer.presence(Package::Gopls)
                        == Some(Presence::NeedsGo) =>
                {
                    installs(cx).closed.remove(&Package::Gopls);
                    self.show_needs_go(window, cx);
                }
                _ => continue,
            }
            offered = true;
        }
        offered
    }
}

/// This window's offers, kept in its language server model.
pub(crate) type Offers = BTreeMap<Package, OfferToast>;

#[cfg(any(test, feature = "visual-test"))]
impl Shell {
    /// Installs through `source` into `data_dir`, with offers on; servers
    /// run once installed there (the fake `FakeInstalled` launcher).
    pub(crate) fn set_lsp_installer(
        &mut self,
        data_dir: PathBuf,
        source: InstallSource,
        launcher_script: coris_lsp::testing::Script,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.set_global(LspInstalls {
            installer: Installer::new(data_dir, Vec::new(), source),
            closed: BTreeSet::new(),
            shown: BTreeSet::new(),
            offers: true,
        });
        self.listen_installs(window, cx);
        self.set_lsp_launcher(
            coris_lsp::Launcher::FakeInstalled(std::sync::Arc::new(move |_| {
                launcher_script.clone()
            })),
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use coris_lsp::ServerKey;
    use coris_lsp::installer::FakeInstall;
    use coris_lsp::testing::Script;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{act, user_text, wait, with_proj, written_switch};
    use crate::lsp_panel::tests::press_button;

    const OFFER: &str = "lsp-offer-taplo";

    struct Offering {
        o: Opened,
        installs: Arc<AtomicUsize>,
        _data: tempfile::TempDir,
    }

    /// `proj` with TOML files, its servers on or off, trusted or not; the
    /// fake installs count their runs and fail the first `failures` times.
    fn offering(cx: &mut TestAppContext, on: bool, trusted: bool, failures: usize) -> Offering {
        offering_with(cx, on, trusted, failures, json!({}))
    }

    /// As [`offering`], with more `lsp` settings and installs that take
    /// 300 ms.
    fn offering_with(
        cx: &mut TestAppContext,
        on: bool,
        trusted: bool,
        failures: usize,
        more: serde_json::Value,
    ) -> Offering {
        let o = open_proj(cx, |proj| {
            write(proj, "Cargo.toml", "[package]\n");
            write(proj, "b.toml", "a = 1\n");
            write(proj, "main.go", "package main\n");
            write(
                &proj.parent().unwrap().join("user"),
                "settings.json",
                &with_proj(
                    &{
                        let mut lsp = json!({ "folders": { "<proj>": { "enabled": on } } });
                        for (k, v) in more.as_object().cloned().unwrap_or_default() {
                            lsp[k] = v;
                        }
                        json!({ "lsp": lsp }).to_string()
                    },
                    proj,
                ),
            );
            write(proj.parent().unwrap(), "outside.toml", "x = 1\n");
        });
        let data = tempfile::tempdir().unwrap();
        let installs = Arc::new(AtomicUsize::new(0));
        let counted = installs.clone();
        let slow = !more.as_object().is_none_or(|m| m.is_empty());
        let fake: FakeInstall = Arc::new(move |_, _| {
            if slow {
                std::thread::sleep(Duration::from_millis(300));
            }
            if counted.fetch_add(1, Ordering::SeqCst) < failures {
                Err("offline".into())
            } else {
                Ok("1.0.0".into())
            }
        });
        let root = o.proj();
        let dir = data.path().to_path_buf();
        act(cx, &o, move |shell, window, cx| {
            if trusted {
                shell.state.set_trusted(&root, true).unwrap();
            }
            shell.set_lsp_installer(
                dir,
                InstallSource::Fake(fake),
                Script::default(),
                window,
                cx,
            );
        });
        Offering {
            o,
            installs,
            _data: data,
        }
    }

    fn open(cx: &mut TestAppContext, o: &Opened, path: PathBuf) {
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
    }

    fn texts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::texts(w, cx))
    }

    fn extras(cx: &mut TestAppContext, o: &Opened) -> Vec<(Option<String>, Option<String>)> {
        with(cx, o.window, |w, cx| toast::extras(w, cx))
    }

    fn taplo(cx: &mut TestAppContext, o: &Opened) -> coris_lsp::ServerState {
        let key = ServerKey {
            project_root: o.proj(),
            server: "taplo".into(),
        };
        act(cx, o, move |s, _, cx| s.lsp.read(cx).registry.state(&key))
    }

    fn offered(cx: &mut TestAppContext, o: &Opened) {
        wait(cx, "the offer", |cx| present(cx, o.window, OFFER));
    }

    fn pass(cx: &mut TestAppContext, secs: u64) {
        for _ in 0..secs * 10 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn opening_a_file_offers_once_and_install_starts_it_in_a_folder_that_is_on(
        cx: &mut TestAppContext,
    ) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        let started = Instant::now();
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        assert!(started.elapsed() < Duration::from_secs(1), "SC-004");
        assert_eq!(
            texts(cx, o),
            [
                "TOML language support is not installed. Install it to get errors, hover and completion?"
            ]
        );
        assert_eq!(taplo(cx, o), coris_lsp::ServerState::NotInstalled);
        // Another file of the same package adds nothing (US1 s8).
        open(cx, o, o.proj().join("b.toml"));
        pass(cx, 1);
        assert_eq!(texts(cx, o).len(), 1);
        assert_eq!(
            f.installs.load(Ordering::SeqCst),
            0,
            "nothing before Install"
        );

        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        assert_eq!(f.installs.load(Ordering::SeqCst), 1);
        wait(cx, "running", |cx| taplo(cx, o).is_running());
        // Nothing left to do: it goes after 3 s once the pointer leaves it.
        with(cx, o.window, |w, cx| w.hover("status-bar", cx));
        pass(cx, 4);
        assert!(!present(cx, o.window, OFFER));
    }

    #[gpui_kit::test]
    fn in_a_folder_that_is_off_install_starts_nothing_and_offers_start(cx: &mut TestAppContext) {
        let f = offering(cx, false, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        assert_eq!(extras(cx, o), [(None, Some("Start for proj".into()))]);
        pass(cx, 5);
        assert_eq!(taplo(cx, o), coris_lsp::ServerState::Off, "SC-006");

        click(cx, o.window, &format!("{OFFER}-action"));
        assert_eq!(written_switch(o), Some(true));
        wait(cx, "running", |cx| taplo(cx, o).is_running());
        assert!(!present(cx, o.window, OFFER));
    }

    #[gpui_kit::test]
    fn a_folder_that_is_not_trusted_runs_nothing_after_install(cx: &mut TestAppContext) {
        let f = offering(cx, true, false, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        pass(cx, 1);
        assert!(!taplo(cx, o).is_running());
        assert_ne!(taplo(cx, o), coris_lsp::ServerState::NotInstalled);
    }

    #[gpui_kit::test]
    fn closing_the_offer_keeps_it_away_for_this_run(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-dismiss"));
        assert!(!present(cx, o.window, OFFER));
        act(cx, o, |s, _, cx| {
            s.lsp.update(cx, |lsp, _| lsp.open.clear())
        });
        open(cx, o, o.proj().join("b.toml"));
        pass(cx, 1);
        assert!(!present(cx, o.window, OFFER));
        assert_eq!(f.installs.load(Ordering::SeqCst), 0, "SC-003");
        assert!(with(cx, o.window, |_, cx| installs(cx)
            .closed
            .contains(&Package::Taplo)));
    }

    #[gpui_kit::test]
    fn a_failed_install_says_why_and_retry_installs(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 1);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "failed", |cx| texts(cx, o) == ["Couldn't install TOML"]);
        assert_eq!(
            extras(cx, o),
            [(Some("offline".into()), Some("Retry".into()))]
        );
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        assert_eq!(f.installs.load(Ordering::SeqCst), 2);
    }

    #[gpui_kit::test]
    fn a_file_outside_every_folder_is_offered_and_runs_nowhere(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().parent().unwrap().join("outside.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        assert_eq!(extras(cx, o), [(None, None)]);
        // No folder's server serves it (the folder's own TOML files start
        // taplo there).
        let outside = o.proj().parent().unwrap().join("outside.toml");
        assert!(act(cx, o, move |s, _, cx| {
            s.lsp.read(cx).registry.folder_of(&outside).is_none()
        }));
    }

    #[gpui_kit::test]
    fn the_install_shows_the_runtime_download_then_the_packages(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        // 0: downloading Node.js, 1: installing packages, 2: done.
        let stage = Arc::new(AtomicUsize::new(0));
        let gate = stage.clone();
        let fake: FakeInstall = Arc::new(move |_, report| {
            report(Step::DownloadingRuntime, 12_000_000, 30_000_000);
            while gate.load(Ordering::SeqCst) < 1 {
                std::thread::sleep(Duration::from_millis(5));
            }
            report(Step::InstallingPackages, 0, 0);
            while gate.load(Ordering::SeqCst) < 2 {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok("1.0.0".into())
        });
        let dir = f._data.path().to_path_buf();
        act(cx, o, move |shell, window, cx| {
            shell.set_lsp_installer(
                dir,
                InstallSource::Fake(fake),
                Script::default(),
                window,
                cx,
            );
        });
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        let detail = |cx: &mut TestAppContext| extras(cx, o).first().and_then(|e| e.0.clone());
        wait(cx, "the runtime download", |cx| {
            detail(cx).as_deref() == Some("Downloading Node.js \u{b7} 12 of 30 MB")
        });
        assert_eq!(texts(cx, o), ["Installing TOML\u{2026}"]);
        stage.store(1, Ordering::SeqCst);
        wait(cx, "the packages", |cx| {
            detail(cx).as_deref() == Some("Installing packages\u{2026}")
        });
        stage.store(2, Ordering::SeqCst);
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
    }

    #[gpui_kit::test]
    fn a_file_no_server_knows_offers_nothing(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        write(&o.proj(), "notes.xyz", "plain\n");
        open(cx, o, o.proj().join("notes.xyz"));
        pass(cx, 1);
        assert!(texts(cx, o).is_empty());
        assert_eq!(f.installs.load(Ordering::SeqCst), 0);
    }

    /// Installs taplo through the offer and opens Settings › Language
    /// servers.
    fn installed_and_listed(cx: &mut TestAppContext, o: &Opened) {
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "installed", |cx| texts(cx, o) == ["TOML installed"]);
        act(cx, o, |s, _, cx| s.open_lsp_settings(cx));
        wait(cx, "the Installed card", |cx| {
            present(cx, o.window, "lsp-installed-taplo-row")
        });
    }

    #[gpui_kit::test]
    fn the_language_servers_page_scrolls(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        // A file of each language: a server row each.
        for file in [
            "a.ts", "a.py", "a.json", "a.yaml", "a.html", "a.css", "a.rs",
        ] {
            write(&o.proj(), file, "\n");
        }
        act(cx, o, |s, _, cx| s.refresh_lsp(cx));
        installed_and_listed(cx, o);
        // Every package installed: the Installed card runs past the window.
        with(cx, o.window, |_, cx| {
            for package in Package::ALL {
                installs(cx).installer.install(package);
            }
        });
        wait(cx, "every row", |cx| {
            present(cx, o.window, "lsp-installed-gopls-row")
                && present(cx, o.window, "lsp-installed-yaml-row")
        });
        let bottom = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, _| {
                w.find("lsp-page-saved-as").bounds().bottom()
            })
        };
        let page = with(cx, o.window, |w, _| w.find("lsp-page").bounds());
        assert!(bottom(cx) > page.bottom(), "the end starts below the fold");
        let delta =
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-2000.)));
        with(cx, o.window, |w, cx| w.scroll("lsp-page", delta, cx));
        assert!(bottom(cx) <= page.bottom(), "scrolled into view");
    }

    #[gpui_kit::test]
    fn uninstall_stops_the_server_and_the_offer_comes_back(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        installed_and_listed(cx, o);
        wait(cx, "running", |cx| taplo(cx, o).is_running());
        assert_eq!(
            label(cx, o.window, "lsp-installed-taplo-origin"),
            "Installed by Coris"
        );
        click(cx, o.window, "lsp-installed-taplo-uninstall");
        wait(cx, "removed from the card", |cx| {
            !present(cx, o.window, "lsp-installed-taplo-row")
        });
        // It looks for another copy first, starting for a moment.
        wait(cx, "not installed", |cx| {
            taplo(cx, o) == coris_lsp::ServerState::NotInstalled
        });
        assert!(!coris_lsp::install::package_dir(f._data.path(), Package::Taplo).exists());

        write(&o.proj(), "c.toml", "c = 3\n");
        open(cx, o, o.proj().join("c.toml"));
        wait(cx, "the offer again", |cx| {
            texts(cx, o)
                .iter()
                .any(|t| t.starts_with("TOML language support is not installed"))
        });
    }

    #[gpui_kit::test]
    fn turning_a_package_off_everywhere_stops_its_offers(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        installed_and_listed(cx, o);
        click(cx, o.window, "lsp-installed-taplo-off");
        let user: serde_json::Value = serde_json::from_str(&user_text(o)).unwrap();
        assert_eq!(user["lsp"]["servers"]["taplo"]["enabled"], json!(false));
        wait(cx, "stopped", |cx| !taplo(cx, o).is_running());
        assert!(present(cx, o.window, "lsp-installed-taplo-on"));

        click(cx, o.window, "lsp-installed-taplo-uninstall");
        wait(cx, "removed", |cx| {
            !present(cx, o.window, "lsp-installed-taplo-row")
        });
        with(cx, o.window, |w, cx| w.hover("status-bar", cx));
        pass(cx, 4);
        assert!(!present(cx, o.window, OFFER), "the installed note left");
        write(&o.proj(), "c.toml", "c = 3\n");
        open(cx, o, o.proj().join("c.toml"));
        pass(cx, 1);
        assert!(!present(cx, o.window, OFFER), "turned off: no offer");
    }

    #[gpui_kit::test]
    fn go_without_go_says_so_and_has_no_install(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("main.go"));
        wait(cx, "the go notice", |cx| {
            present(cx, o.window, "lsp-offer-gopls")
        });
        assert_eq!(
            texts(cx, o),
            ["Go language support needs Go. Install Go, then reopen the file."]
        );
        assert_eq!(extras(cx, o), [(None, None)]);
    }

    fn menu_row(cx: &mut TestAppContext, o: &Opened, package: &str) -> Option<String> {
        let id = format!("lsp-install-proj-{package}-text");
        present(cx, o.window, &id).then(|| crate::git_panel::tests::label(cx, o.window, &id))
    }

    fn open_menu(cx: &mut TestAppContext, o: &Opened, package: &str) {
        click(cx, o.window, "status-lsp");
        let package = package.to_owned();
        wait(cx, "the menu row", |cx| menu_row(cx, o, &package).is_some());
    }

    /// Real servers, by hand: a copy of Coris's `lsp` data folder (set
    /// `CORIS_REAL_LSP` to it) runs on the machine's login `PATH`, in a
    /// folder of TypeScript, JSON and YAML files.
    ///
    /// `CORIS_REAL_LSP=~/Library/Application\ Support/Coris/lsp cargo test
    /// -p coris_ui --lib real_servers -- --ignored --nocapture`
    #[gpui_kit::test]
    #[ignore = "runs real language servers from CORIS_REAL_LSP"]
    fn real_servers_in_a_folder_of_typescript_json_and_yaml(cx: &mut TestAppContext) {
        let source = PathBuf::from(std::env::var("CORIS_REAL_LSP").expect("CORIS_REAL_LSP"));
        let o = open_proj(cx, |proj| {
            write(
                proj,
                "package.json",
                "{ \"name\": \"real\", \"version\": \"1.0.0\" }\n",
            );
            write(
                proj,
                "tsconfig.json",
                "{ \"compilerOptions\": { \"strict\": true } }\n",
            );
            write(proj, "a.ts", "export const n: number = \"text\";\n");
            write(proj, "b.yaml", "name: real\nitems:\n  - one\n");
            write(
                &proj.parent().unwrap().join("user"),
                "settings.json",
                &with_proj(
                    &json!({ "lsp": { "folders": { "<proj>": { "enabled": true } } } }).to_string(),
                    proj,
                ),
            );
        });
        let data = tempfile::tempdir().unwrap();
        let copied = std::process::Command::new("cp")
            .arg("-R")
            .arg(&source)
            .arg(data.path().join("lsp"))
            .status()
            .unwrap();
        assert!(copied.success());
        let env: Vec<(std::ffi::OsString, std::ffi::OsString)> =
            coris_terminal::login_environment().to_vec();
        let (root, dir) = (o.proj(), data.path().to_path_buf());
        act(cx, &o, move |shell, window, cx| {
            shell.state.set_trusted(&root, true).unwrap();
            cx.set_global(LspInstalls {
                installer: Installer::new(dir, env.clone(), InstallSource::Real),
                closed: BTreeSet::new(),
                shown: BTreeSet::new(),
                offers: true,
            });
            shell.listen_installs(window, cx);
            shell.set_lsp_launcher(coris_lsp::Launcher::Process, cx);
            shell.lsp.update(cx, |lsp, _| lsp.set_env(env));
            shell.refresh_lsp(cx);
        });
        let servers = [
            "typescript-language-server",
            "vscode-json-language-server",
            "yaml-language-server",
        ];
        let states = |cx: &mut TestAppContext| -> Vec<coris_lsp::ServerState> {
            let root = o.proj();
            servers
                .iter()
                .map(|s| {
                    let key = ServerKey {
                        project_root: root.clone(),
                        server: (*s).into(),
                    };
                    act(cx, &o, move |shell, _, cx| {
                        shell.lsp.read(cx).registry.state(&key)
                    })
                })
                .collect()
        };
        let menu = |cx: &mut TestAppContext| -> Vec<(String, String)> {
            click(cx, o.window, "status-lsp");
            let mut rows = vec![(
                "folder".to_owned(),
                label(cx, o.window, "lsp-folder-summary-proj"),
            )];
            for s in servers {
                let id = format!("lsp-server-state-proj-{s}");
                if present(cx, o.window, &id) {
                    rows.push((s.to_owned(), label(cx, o.window, &id)));
                }
            }
            for p in Package::ALL {
                let id = format!("lsp-install-proj-{}-text", p.name());
                if present(cx, o.window, &id) {
                    rows.push((p.name().to_owned(), label(cx, o.window, &id)));
                }
            }
            click(cx, o.window, "status-lsp");
            rows
        };
        let settle = |cx: &mut TestAppContext, secs: u64| {
            let until = Instant::now() + Duration::from_secs(secs);
            while Instant::now() < until {
                cx.executor().advance_clock(Duration::from_millis(50));
                cx.run_until_parked();
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        settle(cx, 10);
        let before = menu(cx);
        println!("on, nothing open: {:?}\n  menu {before:?}", states(cx));
        assert_eq!(
            before[0].1, "3 of 3 running",
            "all start before a file opens"
        );
        assert!(
            before[1..].iter().all(|(_, text)| text == "Running"),
            "{before:?}"
        );
        for file in ["a.ts", "package.json", "b.yaml"] {
            open(cx, &o, o.proj().join(file));
            settle(cx, 4);
            println!("opened {file}: {:?}\n  menu {:?}", states(cx), menu(cx));
            println!("  toasts {:?}", texts(cx, &o));
        }
        let all_running = states(cx).iter().all(|s| s.is_running());
        assert!(all_running, "every server runs: {:?}", states(cx));
        // The type error of `a.ts` comes back from the real server.
        let errors = act(cx, &o, |shell, _, cx| shell.lsp_problem_counts(cx))
            .unwrap()
            .0;
        println!("problems: {errors} errors");
        assert!(errors >= 1, "a.ts has a type error");
        // Presence with no login environment (the bug) and with it.
        for (what, env) in [
            ("no env", Vec::new()),
            ("login env", coris_terminal::login_environment().to_vec()),
        ] {
            let installer = Installer::new(data.path().to_path_buf(), env, InstallSource::Real);
            let mut events = installer.subscribe();
            for p in [
                Package::TypeScript,
                Package::VscodeLangservers,
                Package::Yaml,
            ] {
                installer.check(p);
            }
            let mut seen = Vec::new();
            let until = Instant::now() + Duration::from_secs(10);
            while seen.len() < 3 && Instant::now() < until {
                if let Ok(InstallEvent::Checked(p, presence)) = events.try_recv() {
                    seen.push((p, presence));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("presence with {what}: {seen:?}");
        }
        let shown = menu(cx);
        assert_eq!(shown[0].1, "3 of 3 running");
        assert!(
            shown[1..].iter().all(|(_, text)| text == "Running"),
            "{shown:?}"
        );
        assert!(texts(cx, &o).is_empty(), "nothing to offer: all installed");
    }

    #[gpui_kit::test]
    fn start_server_on_a_server_that_is_not_installed_offers_it(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-dismiss"));
        open_menu(cx, o, "taplo");
        let state = label(cx, o.window, "lsp-server-state-proj-taplo");
        assert_eq!(state, "Not installed");
        assert_eq!(label(cx, o.window, "lsp-folder-dot-proj"), "Waiting");
        press_button(cx, o, "stop", "proj-taplo");
        assert!(present(cx, o.window, OFFER), "Start Server offers it");
        assert!(!present(cx, o.window, "lsp-panel"), "the panel makes way");
        assert_eq!(
            f.installs.load(Ordering::SeqCst),
            0,
            "nothing before Install"
        );

        click(cx, o.window, &format!("{OFFER}-dismiss"));
        open_menu(cx, o, "taplo");
        press_button(cx, o, "restart", "proj-taplo");
        assert!(present(cx, o.window, OFFER), "Restart Server offers it");
    }

    #[gpui_kit::test]
    fn starting_a_folder_offers_its_servers_that_are_not_installed(cx: &mut TestAppContext) {
        let f = offering(cx, false, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-dismiss"));
        open_menu(cx, o, "taplo");
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert_eq!(written_switch(o), Some(true));
        assert!(present(cx, o.window, OFFER), "Start offers it");
    }

    #[gpui_kit::test]
    fn the_menu_says_a_language_is_not_installed_and_install_brings_the_offer_back(
        cx: &mut TestAppContext,
    ) {
        let f = offering(cx, false, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-dismiss"));
        open_menu(cx, o, "taplo");
        assert_eq!(menu_row(cx, o, "taplo").unwrap(), "TOML not installed");
        click(cx, o.window, "lsp-install-proj-taplo-action");
        assert!(present(cx, o.window, OFFER), "the closed offer is back");
        assert!(!with(cx, o.window, |_, cx| installs(cx)
            .closed
            .contains(&Package::Taplo)));
    }

    #[gpui_kit::test]
    fn the_menu_shows_an_install_under_way(cx: &mut TestAppContext) {
        let f = offering_with(cx, false, true, 0, json!({ "servers": {} }));
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        open_menu(cx, o, "taplo");
        assert_eq!(menu_row(cx, o, "taplo").unwrap(), "Installing TOML\u{2026}");
    }

    #[gpui_kit::test]
    fn with_downloads_off_there_is_no_offer_and_the_menu_points_to_settings(
        cx: &mut TestAppContext,
    ) {
        let f = offering_with(cx, false, true, 0, json!({ "auto_download": false }));
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        pass(cx, 1);
        assert!(!present(cx, o.window, OFFER));
        open_menu(cx, o, "taplo");
        assert_eq!(menu_row(cx, o, "taplo").unwrap(), "taplo is not installed");
        assert!(present(cx, o.window, "lsp-install-proj-taplo-action"));
        click(cx, o.window, "lsp-install-proj-taplo-action");
        assert!(!present(cx, o.window, "lsp-panel"));
    }

    #[gpui_kit::test]
    fn the_menu_says_go_needs_go(cx: &mut TestAppContext) {
        let f = offering(cx, false, true, 0);
        let o = &f.o;
        open_menu(cx, o, "gopls");
        assert_eq!(
            menu_row(cx, o, "gopls").unwrap(),
            "Go needs the Go toolchain"
        );
        assert!(!present(cx, o.window, "lsp-install-proj-gopls-action"));
    }

    /// A second window on another trusted folder with servers on, sharing
    /// the installs of the first.
    fn second_window(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, |proj| {
            write(proj, "c.toml", "c = 1\n");
            write(
                &proj.parent().unwrap().join("user"),
                "settings.json",
                &with_proj(
                    &json!({ "lsp": { "folders": { "<proj>": { "enabled": true } } } }).to_string(),
                    proj,
                ),
            );
        });
        let root = o.proj();
        act(cx, &o, move |shell, window, cx| {
            shell.state.set_trusted(&root, true).unwrap();
            shell.listen_installs(window, cx);
            shell.set_lsp_launcher(
                coris_lsp::Launcher::FakeInstalled(Arc::new(|_| Script::default())),
                cx,
            );
        });
        o
    }

    #[gpui_kit::test]
    fn one_install_serves_every_window_and_survives_the_window_that_asked(cx: &mut TestAppContext) {
        let f = offering_with(cx, true, true, 0, json!({ "servers": {} }));
        let a = &f.o;
        let b = second_window(cx);
        open(cx, &b, b.proj().join("c.toml"));
        wait(cx, "b waits", |cx| {
            taplo(cx, &b) == coris_lsp::ServerState::NotInstalled
        });
        open(cx, a, a.proj().join("Cargo.toml"));
        // One offer for the process: whichever window asked first shows it.
        let shown = |cx: &mut TestAppContext| {
            [a.window, b.window]
                .into_iter()
                .filter(|w| present(cx, *w, OFFER))
                .count()
        };
        wait(cx, "an offer", |cx| shown(cx) == 1);
        let asked = if present(cx, a.window, OFFER) { a } else { &b };
        click(cx, asked.window, &format!("{OFFER}-action"));
        // The window that asked goes; the install goes on (US2 s6).
        let other = if std::ptr::eq(asked, a) { &b } else { a };
        cx.update_window(asked.window.into(), |_, window, _| window.remove_window())
            .unwrap();
        wait(cx, "the other window's server", |cx| {
            taplo(cx, other).is_running()
        });
        assert_eq!(f.installs.load(Ordering::SeqCst), 1, "one install (FR-008)");
        let copies = std::fs::read_dir(f._data.path().join("lsp/taplo"))
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().join("installed.json").is_file())
            .count();
        assert_eq!(copies, 1, "the copy is kept, once for the machine");
    }

    #[gpui_kit::test]
    fn an_installed_package_is_never_offered_again(cx: &mut TestAppContext) {
        let f = offering(cx, true, true, 0);
        let o = &f.o;
        open(cx, o, o.proj().join("Cargo.toml"));
        offered(cx, o);
        click(cx, o.window, &format!("{OFFER}-action"));
        wait(cx, "running", |cx| taplo(cx, o).is_running());
        with(cx, o.window, |w, cx| w.hover("status-bar", cx));
        pass(cx, 4);
        assert!(!present(cx, o.window, OFFER));
        // A new installer, as after a restart, finds Coris's copy.
        let dir = f._data.path().to_path_buf();
        act(cx, o, move |shell, window, cx| {
            shell.set_lsp_installer(
                dir,
                InstallSource::Fake(Arc::new(|_, _| Err("no".into()))),
                Script::default(),
                window,
                cx,
            );
        });
        open(cx, o, o.proj().join("b.toml"));
        wait(cx, "running again", |cx| taplo(cx, o).is_running());
        pass(cx, 1);
        assert!(!present(cx, o.window, OFFER));
    }
}
