//! The one update model of the app (`045` research R11): it checks the
//! release list on its own (10 s after start, then every 6 hours, while
//! "Check for updates automatically" is on) and on "Check now"; a newer
//! release is downloaded and verified only when the user presses Update,
//! and Coris then restarts into it (`047`). It holds the [`UpdateState`]
//! every window renders. The deciding and the verifying live in
//! `coris_workspace::updates`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use coris_settings::{Scope, UpdateChannel, UpdateSettings};
use coris_workspace::StateStore;
use coris_workspace::updates::{
    self, ApplyMode, CheckContext, Downloaded, FetchError, InstallKind, Offer, ReadyInfo,
    UpdateDir, UpdateRecord, UpdateState,
};
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Context, Entity, Global, Window};

use crate::banner::{Banner, Handler, Tone};
use crate::toast::{self, Toast};

/// The version this build is.
pub(crate) const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// What a refused swap on macOS says (research R8, the T014a spike).
const REFUSED_ON_MACOS: &str = "macOS did not allow Coris to replace itself. Allow Coris in System \
     Settings › Privacy & Security › App Management, then restart Coris.";

/// The first automatic check, after the start settles.
const FIRST_CHECK: Duration = Duration::from_secs(10);
/// The automatic checks after that.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the download's progress is read.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// Asks for the release list; replaced in tests.
pub type ReleaseSource = Arc<dyn Fn() -> Result<String, String> + Send + Sync>;

/// Fetches an offer's files; replaced in tests.
pub type Downloader =
    Arc<dyn Fn(&UpdateDir, &Offer) -> Result<Downloaded, FetchError> + Send + Sync>;

/// Starts the helper (`<helper> --update-helper <pending.json>`); replaced
/// in tests.
pub type HelperStarter = Arc<dyn Fn(&Path, &Path) -> std::io::Result<()> + Send + Sync>;

pub(crate) struct UpdateModel {
    pub state: UpdateState,
    /// The running version ([`CURRENT`]); tests set it.
    pub current: String,
    /// How Coris was installed; tests set it.
    pub kind: InstallKind,
    pub source: ReleaseSource,
    pub downloader: Downloader,
    /// The release signing key; tests pass the fixtures' key.
    pub key: String,
    pub dir: UpdateDir,
    /// The running executable, copied out as the helper; tests set it.
    pub exe: PathBuf,
    pub start_helper: HelperStarter,
    /// The user settings file, read when no window is open; tests set it.
    pub settings_file: PathBuf,
    store: Rc<StateStore>,
    pub record: UpdateRecord,
    /// Unix ms now; tests set it.
    pub now: Rc<dyn Fn() -> i64>,
    /// A check is out; a second one waits for it.
    checking: bool,
    /// The window whose menu asked for the check that is out: it is told
    /// the result.
    asked_by: Option<AnyWindowHandle>,
}

/// The global that holds the model.
pub(crate) struct Updates(pub Entity<UpdateModel>);

impl Global for Updates {}

impl UpdateModel {
    /// Creates the model and its global. `automatic` starts the timer of
    /// the automatic checks; it is off for a source build and in tests.
    pub fn install(store: Rc<StateStore>, dir: UpdateDir, automatic: bool, cx: &mut App) {
        let model = cx.new(|cx| {
            let kind = InstallKind::current();
            let mut model = Self {
                state: UpdateState::Idle,
                current: CURRENT.to_owned(),
                kind,
                source: Arc::new(updates::release_list),
                downloader: Arc::new(|dir: &UpdateDir, offer: &Offer| dir.download(offer)),
                key: updates::PUBLIC_KEY.to_owned(),
                dir,
                exe: std::env::current_exe().unwrap_or_default(),
                start_helper: Arc::new(start_helper),
                settings_file: crate::startup::user_settings_file(),
                record: store.update_record(),
                store,
                now: Rc::new(now_ms),
                checking: false,
                asked_by: None,
            };
            if automatic {
                model.schedule(cx);
            }
            model
        });
        cx.set_global(Updates(model));
    }

    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Updates>().map(|u| u.0.clone())
    }

    /// The automatic checks: each asks the windows' user settings first, so
    /// turning the switch off stops them at once (FR-002).
    fn schedule(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut wait = FIRST_CHECK;
            loop {
                cx.background_executor().timer(wait).await;
                wait = CHECK_EVERY;
                // Before the update: with no window open it reads the model.
                let settings = cx.update(|cx| user_update_settings(cx));
                let alive = this.update(cx, |model, cx| {
                    if let Some(settings) = settings
                        && settings.auto_check
                    {
                        model.check(false, &settings, cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Asks for the release list in the background. `manual` is "Check now"
    /// (and the menu): it shows its result whatever it is, and ignores a
    /// dismissed or skipped version (data-model.md, Rules).
    pub fn check(&mut self, manual: bool, settings: &UpdateSettings, cx: &mut Context<Self>) {
        if self.checking {
            // The user joins an automatic check: its result shows too.
            if manual {
                self.state = UpdateState::Checking { manual };
                cx.notify();
            }
            return;
        }
        if matches!(self.state, UpdateState::Downloading { .. }) {
            return;
        }
        self.checking = true;
        let before = std::mem::replace(&mut self.state, UpdateState::Checking { manual });
        let source = self.source.clone();
        let settings = settings.clone();
        let task = cx.background_executor().spawn(async move { source() });
        cx.spawn(async move |this, cx| {
            let reply = task.await;
            this.update(cx, |model, cx| {
                let manual = model.state == UpdateState::Checking { manual: true };
                model.checked(reply, before, manual, &settings, cx);
                if let Some(window) = model.asked_by.take() {
                    // Outside this model's update: the toast reads it.
                    cx.defer(move |cx| {
                        window
                            .update(cx, |_, window, cx| show_result(window, cx))
                            .ok();
                    });
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn checked(
        &mut self,
        reply: Result<String, String>,
        before: UpdateState,
        manual: bool,
        settings: &UpdateSettings,
        cx: &mut Context<Self>,
    ) {
        self.checking = false;
        let found = reply.and_then(|json| {
            updates::newest(&json, &self.current, settings.channel, &self.kind)
                .map_err(|e| e.to_string())
        });
        let found = match found {
            Ok(found) => found,
            Err(reason) => {
                // An automatic check says nothing (spec Edge Cases).
                self.state = if manual {
                    UpdateState::CheckFailed(reason)
                } else {
                    before
                };
                cx.notify();
                return;
            }
        };
        self.record.last_checked = Some((self.now)());
        if let Some(offer) = &found {
            self.record.for_new_version(&offer.version);
        }
        self.save_record();
        let found = found.filter(|offer| !self.record.suppresses(&offer.version, manual));
        // A version already downloaded stays as it is.
        if let (UpdateState::Ready { offer: kept }, Some(offer)) = (&before, &found)
            && kept.version == offer.version
        {
            self.state = before;
            cx.notify();
            return;
        }
        self.state = UpdateState::after_check(
            found,
            &CheckContext {
                kind: &self.kind,
                manual,
            },
        );
        cx.notify();
    }

    /// Fetches and verifies `offer` in the background; on success it is
    /// *Ready* and Coris restarts into it through the quit flow, which asks
    /// first when work is running (`047`); otherwise *Failed* with the files
    /// gone (FR-005).
    pub fn download(&mut self, offer: Offer, cx: &mut Context<Self>) {
        let total = offer.asset.as_ref().map_or(0, |a| a.size);
        self.state = UpdateState::Downloading {
            offer: offer.clone(),
            received: 0,
            total,
        };
        let (dir, downloader, key, kind) = (
            self.dir.clone(),
            self.downloader.clone(),
            self.key.clone(),
            self.kind.clone(),
        );
        let job = offer.clone();
        let task = cx
            .background_executor()
            .spawn(async move { fetch_and_verify(&dir, &downloader, &key, &kind, &job) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |model, cx| model.downloaded(offer, result, cx))
                .ok();
        })
        .detach();
        self.watch_progress(cx);
        cx.notify();
    }

    fn downloaded(
        &mut self,
        offer: Offer,
        result: Result<(), (String, bool)>,
        cx: &mut Context<Self>,
    ) {
        self.state = match result {
            Ok(()) => {
                // Outside this model's update: the quit flow reads it.
                cx.defer(crate::windows::restart_for_update);
                UpdateState::Ready { offer }
            }
            Err((reason, retry)) => {
                // Nothing unverified is kept (FR-005).
                self.dir.remove_downloads();
                self.dir.remove_ready();
                self.record.fail(&offer.version, retry);
                self.save_record();
                UpdateState::Failed {
                    version: offer.version,
                    reason,
                    retry,
                }
            }
        };
        cx.notify();
    }

    /// Reads the part file's size while the download runs.
    fn watch_progress(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PROGRESS_EVERY).await;
                let going = this.update(cx, |model, cx| {
                    let dir = model.dir.downloads();
                    let UpdateState::Downloading {
                        offer,
                        received,
                        total,
                    } = &mut model.state
                    else {
                        return false;
                    };
                    if let Some(asset) = &offer.asset {
                        let (now, _) = updates::progress(&dir.join(&asset.name), *total);
                        if now != *received {
                            *received = now;
                            cx.notify();
                        }
                    }
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// At start, before [`Self::restore_kept`]: the result of the last swap
    /// (`045` contracts/update-helper.md). A rollback marks the version
    /// failed and deletes it; a success deletes the ready folder; a rename
    /// the system refused keeps it, says why and leaves this run
    /// announce-only, so the next start offers it again.
    pub fn read_result(&mut self, cx: &mut Context<Self>) {
        let Some(result) = updates::take_result(&self.dir) else {
            return;
        };
        let reason = result.reason.unwrap_or_default();
        if result.refused {
            self.kind = InstallKind::Announce(updates::AnnounceReason::Other);
            let reason = if updates::Os::current() == updates::Os::MacOs {
                REFUSED_ON_MACOS.to_owned()
            } else {
                reason
            };
            self.state = UpdateState::Failed {
                version: result.version,
                reason,
                retry: false,
            };
        } else if result.ok {
            self.dir.remove_ready();
        } else {
            self.dir.remove_ready();
            self.record.fail(&result.version, false);
            self.save_record();
            self.state = UpdateState::Failed {
                version: result.version,
                reason,
                retry: false,
            };
        }
        cx.notify();
    }

    /// At start: an update kept from an earlier run is verified again and
    /// shown as *Ready*; one that no longer verifies, is not newer, or that
    /// the channel would not offer is deleted (`045` FR-013).
    pub fn restore_kept(&mut self, settings: &UpdateSettings, cx: &mut Context<Self>) {
        let (dir, kind, key, channel, current) = (
            self.dir.clone(),
            self.kind.clone(),
            self.key.clone(),
            settings.channel,
            self.current.clone(),
        );
        let task = cx
            .background_executor()
            .spawn(async move { updates::kept_update(&dir, &kind, &current, channel, &key) });
        cx.spawn(async move |this, cx| {
            let Some(info) = task.await else {
                return;
            };
            this.update(cx, |model, cx| {
                // A check that started meanwhile decides on its own.
                if model.state == UpdateState::Idle {
                    model.state = UpdateState::Ready {
                        offer: Offer {
                            version: info.version,
                            page_url: info.page_url,
                            asset: None,
                            sums: None,
                            signature: None,
                        },
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The channel changed: a ready version it would not offer goes.
    pub fn channel_changed(&mut self, channel: UpdateChannel, cx: &mut Context<Self>) {
        if let UpdateState::Ready { offer } = &self.state
            && !updates::channel_offers(&offer.version, &self.current, channel)
        {
            self.dir.remove_ready();
            self.state = UpdateState::Idle;
            cx.notify();
        }
    }

    /// The window banner of the state (FR-009): an announced update or a
    /// failure, unless its banner was dismissed in the last 24 hours. An
    /// update this install can apply shows in the title bar's Update button
    /// instead (`047`). The same in every window.
    pub fn banner(&self) -> Option<Banner> {
        let version = self.state.version()?;
        if self.record.banner_hidden(version, (self.now)()) {
            return None;
        }
        let dismiss: Handler = Rc::new(|_, cx| {
            if let Some(model) = Self::global(cx) {
                model.update(cx, |m, cx| m.dismiss_banner(cx));
            }
        });
        // The user pressed Update: any failure says why, also one the next
        // check offers again (`047`).
        if let UpdateState::Failed {
            version, reason, ..
        } = &self.state
        {
            return Some(Banner {
                dismiss: Some(dismiss),
                ..Banner::warning(
                    "banner-update-failed",
                    format!("Update to {version} failed · {reason}"),
                )
            });
        }
        let UpdateState::Available {
            offer,
            download: false,
        } = &self.state
        else {
            return None;
        };
        let url = offer.page_url.clone();
        Some(Banner {
            id: "banner-update-available",
            place: crate::banner::Place::Window,
            text: format!("Coris {} is available", offer.version),
            tone: Tone::Info,
            action: Some((
                "Release notes".into(),
                Rc::new(move |_, cx| cx.open_url(&url)),
            )),
            dismiss: Some(dismiss),
        })
    }

    /// The title bar's Update button (`047`): its label and, while the
    /// download runs, how far it is (0.0 to 1.0). `None` when this install
    /// has nothing to apply.
    pub fn button(&self) -> Option<(String, Option<f32>)> {
        match &self.state {
            UpdateState::Available { download: true, .. } => Some(("Update".to_owned(), None)),
            UpdateState::Downloading {
                received, total, ..
            } => {
                let percent = (received * 100).checked_div(*total).unwrap_or(0).min(100);
                Some((format!("Updating {percent}%"), Some(percent as f32 / 100.)))
            }
            UpdateState::Ready { .. } => Some(("Restart to Update".to_owned(), None)),
            _ => None,
        }
    }

    /// A press on the Update button: downloads the offer, or restarts into
    /// one that is ready (a restart the user cancelled, or one kept from an
    /// earlier run).
    pub fn press(&mut self, cx: &mut Context<Self>) {
        match &self.state {
            UpdateState::Available { download: true, .. } => self.download_offered(cx),
            UpdateState::Ready { .. } => cx.defer(crate::windows::restart_for_update),
            _ => {}
        }
    }

    /// × on the banner: hidden in every window for 24 hours.
    pub fn dismiss_banner(&mut self, cx: &mut Context<Self>) {
        if let Some(version) = self.state.version() {
            let version = version.to_owned();
            self.record.dismiss(&version, (self.now)());
            self.save_record();
            cx.notify();
        }
    }

    /// "Skip this version": hidden until a newer one ships, and a ready
    /// copy is deleted (FR-008).
    pub fn skip_version(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.state,
            UpdateState::Available { .. } | UpdateState::Ready { .. }
        ) {
            return;
        }
        if let Some(version) = self.state.version() {
            let version = version.to_owned();
            self.record.skip(&version);
            self.save_record();
        }
        let (state, delete) = self.state.skipped();
        if delete {
            self.dir.remove_ready();
        }
        self.state = state;
        cx.notify();
    }

    /// Update (the title bar's button, or the Updates row's): the offer
    /// that waits for the user is fetched, then Coris restarts into it.
    pub fn download_offered(&mut self, cx: &mut Context<Self>) {
        if let UpdateState::Available {
            offer,
            download: true,
        } = &self.state
        {
            let offer = offer.clone();
            self.download(offer, cx);
        }
    }

    /// Stages the ready update and starts the helper, which swaps it in
    /// once Coris has exited (FR-006, FR-007). `Ok(false)`: nothing is ready.
    pub fn apply_at_exit(&self, mode: ApplyMode) -> Result<bool, String> {
        if !self.kind.self_updates() || !matches!(self.state, UpdateState::Ready { .. }) {
            return Ok(false);
        }
        let (info, files) = self
            .dir
            .read_ready()
            .ok_or_else(|| "the update is no longer there".to_owned())?;
        let pending = updates::prepare(&self.dir, &self.kind, &info, &files, mode, &self.exe)
            .map_err(|e| e.0)?;
        (self.start_helper)(&self.dir.helper(), &pending).map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn save_record(&self) {
        let _ = self.store.save_update_record(&self.record);
    }

    /// The hint of the Updates row (design: "Coris 0.1.0 · checked 2 hours
    /// ago").
    pub fn hint(&self) -> String {
        match &self.state {
            UpdateState::Idle => match self.record.last_checked {
                Some(at) => format!(
                    "Coris {} · checked {}",
                    self.current,
                    ago((self.now)() - at)
                ),
                None => format!("Coris {}", self.current),
            },
            UpdateState::Checking { manual: true } => "Checking…".to_owned(),
            UpdateState::Checking { manual: false } => format!("Coris {}", self.current),
            UpdateState::UpToDate => "Up to date".to_owned(),
            UpdateState::CheckFailed(reason) => format!("Could not check: {reason}"),
            UpdateState::Available { offer, .. } => {
                format!("Coris {} is available", offer.version)
            }
            UpdateState::Downloading {
                offer,
                received,
                total,
            } => {
                let percent = (received * 100).checked_div(*total).unwrap_or(0);
                format!("Downloading Coris {} · {percent}%", offer.version)
            }
            UpdateState::Ready { offer } => format!("Coris {} is ready", offer.version),
            UpdateState::Failed {
                version, reason, ..
            } => format!("Update to {version} failed: {reason}"),
        }
    }
}

/// The menu's "Check for Updates…": checks and tells the result in a toast
/// of `window`, where the user is, as VS Code does (`045` FR-014).
pub(crate) fn check_from_menu(settings: &UpdateSettings, window: &mut Window, cx: &mut App) {
    let Some(model) = UpdateModel::global(cx) else {
        return;
    };
    model.update(cx, |model, cx| {
        model.check(true, settings, cx);
        if model.checking {
            model.asked_by = Some(window.window_handle());
        }
    });
    show_result(window, cx);
}

/// The toast of the state; each one replaces the last.
fn show_result(window: &mut Window, cx: &mut App) {
    let Some(model) = UpdateModel::global(cx) else {
        return;
    };
    let press: toast::Handler = Rc::new(|_, cx| {
        if let Some(model) = UpdateModel::global(cx) {
            model.update(cx, |model, cx| model.press(cx));
        }
    });
    let model = model.read(cx);
    let toast = match &model.state {
        UpdateState::Checking { .. } => Toast::note("Checking for updates\u{2026}").stay(),
        UpdateState::UpToDate => Toast::note("There are currently no updates available."),
        UpdateState::CheckFailed(reason) => {
            Toast::error("Could not check for updates").detail(reason.clone())
        }
        UpdateState::Available {
            offer,
            download: false,
        } => {
            let url = offer.page_url.clone();
            Toast::note(model.hint())
                .stay()
                .action("Release Notes", Rc::new(move |_, cx| cx.open_url(&url)))
        }
        UpdateState::Available { .. } => Toast::note(model.hint()).stay().action("Update", press),
        UpdateState::Ready { .. } => Toast::note(model.hint())
            .stay()
            .action("Restart to Update", press),
        UpdateState::Downloading { .. } => Toast::note(model.hint()),
        UpdateState::Idle | UpdateState::Failed { .. } => return,
    };
    toast::show(toast.key("update-check").wrap(), window, cx);
}

/// Downloads the offer's files and verifies them; the error says whether
/// the next interval should try again.
fn fetch_and_verify(
    dir: &UpdateDir,
    downloader: &Downloader,
    key: &str,
    kind: &InstallKind,
    offer: &Offer,
) -> Result<(), (String, bool)> {
    let files = downloader(dir, offer).map_err(|e| (e.to_string(), true))?;
    let checked = (|| {
        let sums = std::fs::read(&files.sums).map_err(|e| (e.to_string(), true))?;
        let signature =
            std::fs::read_to_string(&files.signature).map_err(|e| (e.to_string(), true))?;
        let verified = updates::verify(
            key,
            &offer.version,
            &sums,
            &signature,
            &files.asset_name,
            &files.asset,
        )
        .map_err(|e| (e.to_string(), e.retry()))?;
        let info = ReadyInfo {
            version: offer.version.clone(),
            asset: files.asset_name.clone(),
            sha256: verified.sha256,
            kind: kind.name().unwrap_or_default().to_owned(),
            target: kind.target().map(|t| t.to_path_buf()).unwrap_or_default(),
            page_url: offer.page_url.clone(),
        };
        dir.make_ready(&files, &info)
            .map_err(|e| (e.to_string(), true))
    })();
    if checked.is_err() {
        dir.remove_downloads();
    }
    checked
}

/// Starts the helper with its input a pipe: it waits for end of file, which
/// comes when Coris has exited (contracts/update-helper.md).
fn start_helper(helper: &Path, pending: &Path) -> std::io::Result<()> {
    let mut child = Command::new(helper)
        .arg("--update-helper")
        .arg(pending)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // The write end stays open until this process ends.
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// The user layer's update settings: a window's, or with no window open, the
/// user file's.
pub(crate) fn user_update_settings(cx: &App) -> Option<UpdateSettings> {
    if let Some((_, shell)) = crate::windows::Windows::shells(cx).into_iter().next() {
        return Some(shell.read(cx).settings.resolve_at(Scope::User).updates);
    }
    let file = UpdateModel::global(cx)?.read(cx).settings_file.clone();
    Some(
        coris_settings::SettingsStore::new(file)
            .resolve_at(Scope::User)
            .updates,
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// "just now", "5 minutes ago", "2 hours ago", "3 days ago".
fn ago(ms: i64) -> String {
    let minutes = ms.max(0) / 60_000;
    let (count, unit) = match minutes {
        0 => return "just now".to_owned(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::base::Root;
    use gpui_kit::{TestAppContext, WindowHandle};
    use serde_json::json;

    use super::*;
    use crate::Shell;
    use crate::files::tests::open_proj;
    use crate::git_panel::tests::{click, present, with};
    use crate::tests::{open_boot, open_second};

    struct Opened {
        shell: Entity<Shell>,
        dir: PathBuf,
    }

    #[test]
    fn ago_reads_like_the_design() {
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(60_000), "1 minute ago");
        assert_eq!(ago(5 * 60_000), "5 minutes ago");
        assert_eq!(ago(2 * 3_600_000), "2 hours ago");
        assert_eq!(ago(3 * 86_400_000), "3 days ago");
    }

    pub(crate) fn release(tag: &str) -> serde_json::Value {
        let arch = std::env::consts::ARCH;
        let version = tag.trim_start_matches('v');
        let asset = |name: String| json!({ "name": name, "size": 7, "browser_download_url": format!("file:///nowhere/{name}") });
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": false,
            "html_url": format!("https://example.test/{tag}"),
            "assets": [
                asset(format!("coris-{version}-linux-{arch}.tar.gz")),
                asset("SHA256SUMS.txt".into()),
                asset("SHA256SUMS.txt.minisig".into()),
            ],
        })
    }

    pub(crate) struct Fakes {
        pub checks: Arc<AtomicUsize>,
        pub downloads: Arc<AtomicUsize>,
    }

    /// A self-updating install whose sources are counters; the download
    /// always fails, so nothing is verified here.
    pub(crate) fn fake(cx: &mut TestAppContext, reply: Result<String, String>) -> Fakes {
        let checks = Arc::new(AtomicUsize::new(0));
        let downloads = Arc::new(AtomicUsize::new(0));
        let (c, d) = (checks.clone(), downloads.clone());
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.kind = InstallKind::LinuxApp {
                    folder: PathBuf::from("/nowhere/coris.app"),
                };
                m.source = Arc::new(move || {
                    c.fetch_add(1, Ordering::SeqCst);
                    reply.clone()
                });
                m.downloader = Arc::new(move |_: &UpdateDir, _: &Offer| {
                    d.fetch_add(1, Ordering::SeqCst);
                    Err(FetchError("offline".into()))
                });
            })
        });
        Fakes { checks, downloads }
    }

    fn open(cx: &mut TestAppContext) -> Opened {
        let dir = tempfile::tempdir().unwrap().keep();
        let folder = dir.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let boot = crate::Boot::for_test(coris_workspace::Workspace::single(folder), &dir);
        let (_, shell) = open_boot(cx, 1440., 900., boot);
        Opened { shell, dir }
    }

    fn state(cx: &mut TestAppContext) -> UpdateState {
        cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).state.clone())
    }

    pub(crate) fn start_timer(cx: &mut TestAppContext) {
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.schedule(cx))
        });
    }

    fn write_user(o: &Opened, cx: &mut TestAppContext, value: bool) {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.settings
                    .write(Scope::User, "updates.auto_check", value.into())
                    .unwrap()
            })
        });
    }

    #[gpui_kit::test]
    fn the_switch_gates_the_automatic_check(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([]).to_string()));
        write_user(&o, cx, false);
        start_timer(cx);
        cx.executor().advance_clock(FIRST_CHECK * 2);
        cx.run_until_parked();
        assert_eq!(fakes.checks.load(Ordering::SeqCst), 0);
        write_user(&o, cx, true);
        cx.executor().advance_clock(CHECK_EVERY);
        cx.run_until_parked();
        assert_eq!(fakes.checks.load(Ordering::SeqCst), 1);
    }

    #[gpui_kit::test]
    fn a_second_window_starts_nothing_new(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([]).to_string()));
        start_timer(cx);
        let other = o.dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        open_second(
            cx,
            &o.shell,
            coris_workspace::Workspace::single(other),
            &o.dir,
        );
        cx.executor().advance_clock(FIRST_CHECK * 2);
        cx.run_until_parked();
        assert_eq!(fakes.checks.load(Ordering::SeqCst), 1);
    }

    #[gpui_kit::test]
    fn with_no_window_open_the_automatic_check_asks_the_user_file(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([]).to_string()));
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.settings_file = o.dir.join("closed.json"));
            cx.set_global(crate::windows::Windows::default());
        });
        start_timer(cx);
        cx.executor().advance_clock(FIRST_CHECK * 2);
        cx.run_until_parked();
        assert_eq!(fakes.checks.load(Ordering::SeqCst), 1);
    }

    fn check(cx: &mut TestAppContext, o: &Opened, manual: bool) {
        cx.update(|cx| {
            let settings = o.shell.read(cx).settings.resolve_at(Scope::User).updates;
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.check(manual, &settings, cx))
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn offline_says_nothing_on_its_own_and_why_on_check_now(cx: &mut TestAppContext) {
        let o = open(cx);
        fake(cx, Err("no network".into()));
        check(cx, &o, false);
        assert_eq!(state(cx), UpdateState::Idle);
        check(cx, &o, true);
        assert_eq!(state(cx), UpdateState::CheckFailed("no network".into()));
    }

    #[gpui_kit::test]
    fn check_now_works_with_the_switch_off_and_offers_a_download(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        write_user(&o, cx, false);
        check(cx, &o, true);
        assert!(matches!(
            state(cx),
            UpdateState::Available { download: true, .. }
        ));
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0);
        // The check is remembered for "checked … ago".
        let checked = cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .read(cx)
                .record
                .last_checked
        });
        assert!(checked.is_some());
    }

    fn toasts(cx: &mut TestAppContext, window: WindowHandle<Root>) -> Vec<String> {
        with(cx, window, |window, cx| toast::texts(window, cx))
    }

    fn check_in_menu(cx: &mut TestAppContext, window: WindowHandle<Root>) {
        with(cx, window, |window, cx| {
            window.dispatch_action(Box::new(crate::menus::CheckForUpdates), cx)
        });
    }

    #[gpui_kit::test]
    fn the_menu_tells_the_result_in_a_toast_and_opens_no_settings(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        for (reply, text) in [
            (
                Ok(json!([]).to_string()),
                "There are currently no updates available.",
            ),
            (Err("no network".into()), "Could not check for updates"),
            (
                Ok(json!([release("v99.0.0")]).to_string()),
                "Coris 99.0.0 is available",
            ),
        ] {
            let fakes = fake(cx, reply);
            check_in_menu(cx, o.window);
            cx.run_until_parked();
            assert_eq!(fakes.checks.load(Ordering::SeqCst), 1);
            assert_eq!(toasts(cx, o.window), [text]);
        }
        assert!(!present(cx, o.window, "general-page"));
        let fakes = fake(cx, Err("not asked".into()));
        click(cx, o.window, "update-check-action");
        cx.run_until_parked();
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 1);
    }

    #[gpui_kit::test]
    fn an_announced_version_links_its_release_notes_in_the_toast(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.kind = InstallKind::Announce(updates::AnnounceReason::PackageManaged)
            })
        });
        check_in_menu(cx, o.window);
        cx.run_until_parked();
        click(cx, o.window, "update-check-action");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.test/v99.0.0")
        );
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0);
    }

    #[gpui_kit::test]
    fn the_menu_joins_an_automatic_check(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        let fakes = fake(cx, Err("no network".into()));
        with(cx, o.window, |window, cx| {
            let settings = user_update_settings(cx).unwrap();
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.check(false, &settings, cx));
            check_from_menu(&settings, window, cx);
            assert_eq!(toast::texts(window, cx), ["Checking for updates\u{2026}"]);
        });
        cx.run_until_parked();
        assert_eq!(fakes.checks.load(Ordering::SeqCst), 1);
        assert_eq!(state(cx), UpdateState::CheckFailed("no network".into()));
        assert_eq!(toasts(cx, o.window), ["Could not check for updates"]);
    }

    fn press(cx: &mut TestAppContext) {
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.press(cx))
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_check_only_offers_and_update_downloads(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        check(cx, &o, false);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0, "`047`");
        assert_eq!(banner_id(cx), None, "the title bar's button offers it");
        let button = cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).button());
        assert_eq!(button, Some(("Update".to_owned(), None)));
        press(cx);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 1);
    }

    #[gpui_kit::test]
    fn the_button_shows_the_download_in_percent_then_restarts(cx: &mut TestAppContext) {
        open(cx);
        let offer = Offer {
            version: "1.1.0".into(),
            page_url: String::new(),
            asset: None,
            sums: None,
            signature: None,
        };
        let button = |cx: &mut TestAppContext, state: UpdateState| {
            cx.update(|cx| {
                let model = UpdateModel::global(cx).unwrap();
                model.update(cx, |m, _| m.state = state);
                model.read(cx).button()
            })
        };
        let downloading = UpdateState::Downloading {
            offer: offer.clone(),
            received: 42,
            total: 100,
        };
        assert_eq!(
            button(cx, downloading),
            Some(("Updating 42%".to_owned(), Some(0.42)))
        );
        assert_eq!(
            button(
                cx,
                UpdateState::Ready {
                    offer: offer.clone()
                }
            ),
            Some(("Restart to Update".to_owned(), None))
        );
        let announced = UpdateState::Available {
            offer,
            download: false,
        };
        assert_eq!(button(cx, announced), None, "a banner with a link instead");
        assert_eq!(button(cx, UpdateState::Idle), None);
    }

    #[gpui_kit::test]
    fn a_failed_download_is_tried_again_and_a_skipped_version_is_not(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        check(cx, &o, false);
        press(cx);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 1);
        assert!(matches!(state(cx), UpdateState::Failed { retry: true, .. }));
        assert_eq!(banner_id(cx), Some("banner-update-failed"));
        check(cx, &o, false);
        assert!(matches!(
            state(cx),
            UpdateState::Available { download: true, .. }
        ));
        press(cx);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 2);
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.record.skip("99.0.0"))
        });
        check(cx, &o, false);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 2);
        assert_eq!(state(cx), UpdateState::Idle);
    }

    #[gpui_kit::test]
    fn a_downloaded_version_is_not_downloaded_again(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        let offer = cx.update(|cx| {
            let kind = UpdateModel::global(cx).unwrap().read(cx).kind.clone();
            updates::newest(
                &json!([release("v99.0.0")]).to_string(),
                CURRENT,
                coris_settings::UpdateChannel::Stable,
                &kind,
            )
            .unwrap()
            .unwrap()
        });
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.state = UpdateState::Ready { offer })
        });
        check(cx, &o, false);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0);
        assert!(matches!(state(cx), UpdateState::Ready { .. }));
    }

    #[gpui_kit::test]
    fn a_signed_download_becomes_ready_and_restarts(cx: &mut TestAppContext) {
        let o = open(cx);
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../coris_workspace/tests/fixtures/updates");
        let name = "coris-1.1.0-linux-x86_64.tar.gz";
        let source = |file: &str| updates::AssetRef {
            name: file.to_owned(),
            url: format!("file://{}", fixtures.join(file).display()),
            size: 1,
        };
        let offer = Offer {
            version: "1.1.0".into(),
            page_url: "https://example.test/v1.1.0".into(),
            asset: Some(source(name)),
            sums: Some(source("SHA256SUMS-1.1.0.txt")),
            signature: Some(source("SHA256SUMS-1.1.0.txt.minisig")),
        };
        let key = std::fs::read_to_string(fixtures.join("test.pub")).unwrap();
        let data = o.dir.join("data");
        let folder = o.dir.join("coris.app");
        std::fs::create_dir_all(&folder).unwrap();
        let exe = o.dir.join("running-coris");
        std::fs::write(&exe, b"helper").unwrap();
        let started = Arc::new(std::sync::Mutex::new(Vec::<updates::Pending>::new()));
        let record = started.clone();
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, cx| {
                m.current = "1.0.0".into();
                m.kind = InstallKind::LinuxApp { folder };
                m.key = key;
                m.dir = UpdateDir::new(&data);
                m.exe = exe;
                m.start_helper = Arc::new(move |_, pending| {
                    let read = serde_json::from_slice(&std::fs::read(pending)?)?;
                    record.lock().unwrap().push(read);
                    Ok(())
                });
                m.download(offer.clone(), cx);
            })
        });
        cx.run_until_parked();
        assert_eq!(state(cx), UpdateState::Ready { offer });
        let (info, files) = UpdateDir::new(&data).read_ready().unwrap();
        assert_eq!(info.version, "1.1.0");
        assert_eq!(info.kind, "linux-app");
        assert!(files.asset.exists());
        // Nothing runs: Coris restarts into it without a question (`047`).
        let modes: Vec<_> = started.lock().unwrap().iter().map(|p| p.mode).collect();
        assert_eq!(modes, [ApplyMode::Restart]);
    }

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../coris_workspace/tests/fixtures/updates")
    }

    /// Downloads 1.1.0 for a Linux app into `data`, from `asset`, `sums`
    /// and `signature` (paths), with the fixtures' key.
    fn download_from(
        cx: &mut TestAppContext,
        data: &Path,
        asset: &Path,
        sums: &Path,
        signature: &Path,
    ) -> UpdateState {
        let source = |path: &Path, name: &str| updates::AssetRef {
            name: name.to_owned(),
            url: format!("file://{}", path.display()),
            size: 1,
        };
        let offer = Offer {
            version: "1.1.0".into(),
            page_url: String::new(),
            asset: Some(source(asset, "coris-1.1.0-linux-x86_64.tar.gz")),
            sums: Some(source(sums, "SHA256SUMS.txt")),
            signature: Some(source(signature, "SHA256SUMS.txt.minisig")),
        };
        let key = std::fs::read_to_string(fixtures().join("test.pub")).unwrap();
        let data = data.to_path_buf();
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, cx| {
                m.kind = InstallKind::LinuxApp {
                    folder: PathBuf::from("/nowhere/coris.app"),
                };
                m.key = key;
                m.dir = UpdateDir::new(&data);
                m.download(offer, cx);
            })
        });
        cx.run_until_parked();
        state(cx)
    }

    fn record(cx: &mut TestAppContext) -> UpdateRecord {
        cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).record.clone())
    }

    fn banner_id(cx: &mut TestAppContext) -> Option<&'static str> {
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .read(cx)
                .banner()
                .map(|b| b.id)
        })
    }

    #[gpui_kit::test]
    fn a_tampered_asset_is_deleted_and_retried_next_interval(cx: &mut TestAppContext) {
        let o = open(cx);
        let data = o.dir.join("data");
        let tampered = o.dir.join("tampered.tar.gz");
        std::fs::write(&tampered, b"coris 1.1.0 test asset, changed\n").unwrap();
        let f = fixtures();
        let state = download_from(
            cx,
            &data,
            &tampered,
            &f.join("SHA256SUMS-1.1.0.txt"),
            &f.join("SHA256SUMS-1.1.0.txt.minisig"),
        );
        assert!(
            matches!(state, UpdateState::Failed { retry: true, .. }),
            "{state:?}"
        );
        let dir = UpdateDir::new(&data);
        assert!(!dir.downloads().exists() && !dir.ready().exists());
        assert_eq!(record(cx).failed, None);
        assert_eq!(
            banner_id(cx),
            Some("banner-update-failed"),
            "the user pressed Update: a retried failure says why too"
        );
        assert!(!record(cx).suppresses("1.1.0", false));
    }

    #[gpui_kit::test]
    fn a_bad_signature_is_never_offered_again(cx: &mut TestAppContext) {
        let o = open(cx);
        let data = o.dir.join("data");
        let f = fixtures();
        let state = download_from(
            cx,
            &data,
            &f.join("coris-1.1.0-linux-x86_64.tar.gz"),
            &f.join("SHA256SUMS-1.1.0.txt"),
            &f.join("SHA256SUMS-1.1.0.wrong-key.minisig"),
        );
        assert!(
            matches!(state, UpdateState::Failed { retry: false, .. }),
            "{state:?}"
        );
        assert!(!UpdateDir::new(&data).downloads().exists());
        assert_eq!(record(cx).failed.as_deref(), Some("1.1.0"));
        assert!(record(cx).suppresses("1.1.0", true));
        assert_eq!(banner_id(cx), Some("banner-update-failed"));
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.dismiss_banner(cx))
        });
        assert_eq!(banner_id(cx), None);
    }

    #[gpui_kit::test]
    fn a_list_for_an_older_version_is_refused(cx: &mut TestAppContext) {
        let o = open(cx);
        let f = fixtures();
        let state = download_from(
            cx,
            &o.dir.join("data"),
            &f.join("coris-1.1.0-linux-x86_64.tar.gz"),
            &f.join("SHA256SUMS-1.0.0.txt"),
            &f.join("SHA256SUMS-1.0.0.txt.minisig"),
        );
        assert!(
            matches!(state, UpdateState::Failed { retry: false, .. }),
            "{state:?}"
        );
        assert_eq!(record(cx).failed.as_deref(), Some("1.1.0"));
    }

    #[gpui_kit::test]
    fn a_data_folder_that_cannot_be_written_fails_with_a_retry(cx: &mut TestAppContext) {
        let o = open(cx);
        let blocker = o.dir.join("blocker");
        std::fs::write(&blocker, b"").unwrap();
        let f = fixtures();
        let state = download_from(
            cx,
            &blocker.join("data"),
            &f.join("coris-1.1.0-linux-x86_64.tar.gz"),
            &f.join("SHA256SUMS-1.1.0.txt"),
            &f.join("SHA256SUMS-1.1.0.txt.minisig"),
        );
        assert!(
            matches!(state, UpdateState::Failed { retry: true, .. }),
            "{state:?}"
        );
        assert_eq!(record(cx).failed, None);
    }

    #[gpui_kit::test]
    fn a_release_without_a_signature_is_announce_only(cx: &mut TestAppContext) {
        let o = open(cx);
        let mut unsigned = release("v99.0.0");
        unsigned["assets"].as_array_mut().unwrap().pop();
        let fakes = fake(cx, Ok(json!([unsigned]).to_string()));
        check(cx, &o, false);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0);
        assert!(matches!(
            state(cx),
            UpdateState::Available {
                download: false,
                ..
            }
        ));
    }

    /// A ready 1.1.0 kept by a Linux app, and the helper's result.
    fn after_swap(
        cx: &mut TestAppContext,
        o: &Opened,
        result: serde_json::Value,
    ) -> (UpdateDir, InstallKind) {
        let kind = InstallKind::LinuxApp {
            folder: PathBuf::from("/nowhere/coris.app"),
        };
        let dir = keep(&o.dir.join("data"), &kind, "1.1.0");
        std::fs::write(dir.result(), result.to_string()).unwrap();
        let (d, k) = (dir.clone(), kind.clone());
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, cx| {
                m.current = "1.0.0".into();
                m.kind = k;
                m.dir = d;
                m.read_result(cx);
            })
        });
        assert!(!dir.result().exists(), "read once");
        (dir, kind)
    }

    #[gpui_kit::test]
    fn a_rolled_back_update_is_failed_and_deleted(cx: &mut TestAppContext) {
        let o = open(cx);
        let (dir, _) = after_swap(
            cx,
            &o,
            json!({ "version": "1.1.0", "ok": false, "reason": "the new version exited with exit status: 3" }),
        );
        assert!(!dir.ready().exists());
        assert_eq!(record(cx).failed.as_deref(), Some("1.1.0"));
        assert_eq!(banner_id(cx), Some("banner-update-failed"));
        assert_eq!(
            cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).hint()),
            "Update to 1.1.0 failed: the new version exited with exit status: 3"
        );
    }

    #[gpui_kit::test]
    fn a_done_update_removes_the_ready_folder(cx: &mut TestAppContext) {
        let o = open(cx);
        let (dir, _) = after_swap(cx, &o, json!({ "version": "1.1.0", "ok": true }));
        assert!(!dir.ready().exists());
        assert_eq!(record(cx).failed, None);
        assert_eq!(state(cx), UpdateState::Idle);
    }

    #[gpui_kit::test]
    fn a_refused_swap_keeps_the_update_for_the_next_start(cx: &mut TestAppContext) {
        let o = open(cx);
        let (dir, kind) = after_swap(
            cx,
            &o,
            json!({ "version": "1.1.0", "ok": false, "reason": "Permission denied", "refused": true }),
        );
        assert!(dir.ready().exists());
        assert_eq!(record(cx).failed, None);
        assert_eq!(banner_id(cx), Some("banner-update-failed"));
        // This run only announces: the kept update is not offered.
        let announce = cx.update(|cx| {
            !UpdateModel::global(cx)
                .unwrap()
                .read(cx)
                .kind
                .self_updates()
        });
        assert!(announce);
        // The next start, as the same install, offers it again.
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.state = UpdateState::Idle)
        });
        restore(cx, &o, dir, kind);
        assert!(matches!(state(cx), UpdateState::Ready { .. }));
    }

    /// A ready folder with the signed 1.1.0 fixture, kept by `kind`.
    fn keep(data: &Path, kind: &InstallKind, version: &str) -> UpdateDir {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../coris_workspace/tests/fixtures/updates");
        let dir = UpdateDir::new(data);
        let ready = dir.ready();
        std::fs::create_dir_all(&ready).unwrap();
        let asset = "coris-1.1.0-linux-x86_64.tar.gz";
        for (from, to) in [
            (asset, asset),
            ("SHA256SUMS-1.1.0.txt", "SHA256SUMS.txt"),
            ("SHA256SUMS-1.1.0.txt.minisig", "SHA256SUMS.txt.minisig"),
        ] {
            std::fs::copy(fixtures.join(from), ready.join(to)).unwrap();
        }
        let info = ReadyInfo {
            version: version.into(),
            asset: asset.into(),
            sha256: String::new(),
            kind: kind.name().unwrap().into(),
            target: kind.target().unwrap().to_path_buf(),
            page_url: "https://example.test/v1.1.0".into(),
        };
        std::fs::write(ready.join("ready.json"), serde_json::to_vec(&info).unwrap()).unwrap();
        dir
    }

    /// A ready 1.1.0 for a Linux app under `root`, on a model running
    /// 1.0.0; each helper start is recorded as its `pending.json`.
    pub(crate) fn ready_to_install(
        cx: &mut TestAppContext,
        root: &Path,
    ) -> Arc<std::sync::Mutex<Vec<updates::Pending>>> {
        let apps = root.join("apps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::create_dir_all(apps.join("coris.app/bin")).unwrap();
        let kind = InstallKind::LinuxApp {
            folder: apps.join("coris.app"),
        };
        let dir = keep(&root.join("data"), &kind, "1.1.0");
        let exe = root.join("running-coris");
        std::fs::write(&exe, b"helper").unwrap();
        let started = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = started.clone();
        let offer = Offer {
            version: "1.1.0".into(),
            page_url: String::new(),
            asset: None,
            sums: None,
            signature: None,
        };
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.current = "1.0.0".into();
                m.kind = kind;
                m.dir = dir;
                m.exe = exe;
                m.state = UpdateState::Ready { offer };
                m.start_helper = Arc::new(move |_, pending| {
                    let read = serde_json::from_slice(&std::fs::read(pending)?)?;
                    record.lock().unwrap().push(read);
                    Ok(())
                });
            })
        });
        started
    }

    /// The model over `dir`, as `kind`, running 1.0.0 with the fixtures'
    /// key, restores what `dir` keeps.
    fn restore(cx: &mut TestAppContext, o: &Opened, dir: UpdateDir, kind: InstallKind) {
        let key = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../coris_workspace/tests/fixtures/updates/test.pub"),
        )
        .unwrap();
        cx.update(|cx| {
            let settings = o.shell.read(cx).settings.resolve_at(Scope::User).updates;
            UpdateModel::global(cx).unwrap().update(cx, |m, cx| {
                m.current = "1.0.0".into();
                m.kind = kind;
                m.key = key;
                m.dir = dir;
                m.restore_kept(&settings, cx);
            })
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_kept_update_is_ready_after_a_restart(cx: &mut TestAppContext) {
        let o = open(cx);
        let kind = InstallKind::LinuxApp {
            folder: PathBuf::from("/nowhere/coris.app"),
        };
        let data = o.dir.join("data");
        restore(cx, &o, keep(&data, &kind, "1.1.0"), kind);
        assert!(matches!(
            state(cx),
            UpdateState::Ready { ref offer } if offer.version == "1.1.0"
        ));
        assert_eq!(
            cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).hint()),
            "Coris 1.1.0 is ready"
        );
    }

    #[gpui_kit::test]
    fn a_download_shows_its_progress_in_the_hint_and_no_banner(cx: &mut TestAppContext) {
        let _o = open(cx);
        let offer = Offer {
            version: "1.1.0".into(),
            page_url: String::new(),
            asset: None,
            sums: None,
            signature: None,
        };
        let (hint, banner) = cx.update(|cx| {
            let model = UpdateModel::global(cx).unwrap();
            model.update(cx, |m, _| {
                m.state = UpdateState::Downloading {
                    offer,
                    received: 50,
                    total: 200,
                }
            });
            let m = model.read(cx);
            (m.hint(), m.banner().is_some())
        });
        assert_eq!(hint, "Downloading Coris 1.1.0 · 25%");
        assert!(!banner);
    }

    #[gpui_kit::test]
    fn a_kept_update_that_no_longer_verifies_is_deleted(cx: &mut TestAppContext) {
        let o = open(cx);
        let kind = InstallKind::LinuxApp {
            folder: PathBuf::from("/nowhere/coris.app"),
        };
        let data = o.dir.join("data");
        let dir = keep(&data, &kind, "1.1.0");
        std::fs::write(
            dir.ready().join("coris-1.1.0-linux-x86_64.tar.gz"),
            b"changed",
        )
        .unwrap();
        restore(cx, &o, dir.clone(), kind);
        assert_eq!(state(cx), UpdateState::Idle);
        assert!(!dir.ready().exists());
    }

    #[gpui_kit::test]
    fn switching_to_stable_deletes_a_ready_pre_release(cx: &mut TestAppContext) {
        let o = open(cx);
        let data = o.dir.join("data");
        let kind = InstallKind::LinuxApp {
            folder: PathBuf::from("/nowhere/coris.app"),
        };
        let dir = keep(&data, &kind, "99.0.0-beta.1");
        let offer = Offer {
            version: "99.0.0-beta.1".into(),
            page_url: String::new(),
            asset: None,
            sums: None,
            signature: None,
        };
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.current = "1.0.0".into();
                m.dir = dir.clone();
                m.state = UpdateState::Ready { offer };
            });
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(Scope::User, "updates.channel", "preview".into())
                    .unwrap();
                s.apply_settings_change(cx);
            });
        });
        assert!(matches!(state(cx), UpdateState::Ready { .. }));
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(Scope::User, "updates.channel", "stable".into())
                    .unwrap();
                s.apply_settings_change(cx);
            })
        });
        assert_eq!(state(cx), UpdateState::Idle);
        assert!(!dir.ready().exists());
    }

    fn set_kind(cx: &mut TestAppContext, kind: InstallKind) {
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.kind = kind)
        });
    }

    #[gpui_kit::test]
    fn an_announce_only_install_is_told_and_never_downloads(cx: &mut TestAppContext) {
        use updates::AnnounceReason::{Other, PackageManaged};
        let o = open(cx);
        // Other: a tarball, a read-only or translocated macOS app, a source
        // build (whose "Check now" still works).
        for reason in [PackageManaged, Other] {
            let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
            set_kind(cx, InstallKind::Announce(reason));
            for manual in [false, true] {
                cx.update(|cx| {
                    UpdateModel::global(cx)
                        .unwrap()
                        .update(cx, |m, _| m.state = UpdateState::Idle)
                });
                check(cx, &o, manual);
                assert!(
                    matches!(
                        state(cx),
                        UpdateState::Available {
                            download: false,
                            ..
                        }
                    ),
                    "{reason:?}"
                );
            }
            assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0, "{reason:?}");
            let applied = cx.update(|cx| {
                UpdateModel::global(cx)
                    .unwrap()
                    .read(cx)
                    .apply_at_exit(ApplyMode::Quit)
            });
            assert_eq!(applied, Ok(false));
        }
    }

    #[gpui_kit::test]
    fn an_announce_only_install_applies_nothing_at_quit(cx: &mut TestAppContext) {
        let o = open(cx);
        let started = ready_to_install(cx, &o.dir);
        set_kind(cx, InstallKind::Announce(updates::AnnounceReason::Other));
        let applied = cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .read(cx)
                .apply_at_exit(ApplyMode::Quit)
        });
        assert_eq!(applied, Ok(false));
        assert!(started.lock().unwrap().is_empty());
    }

    #[gpui_kit::test]
    fn an_announced_version_has_a_release_notes_banner(cx: &mut TestAppContext) {
        let o = open(cx);
        fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        set_kind(
            cx,
            InstallKind::Announce(updates::AnnounceReason::PackageManaged),
        );
        check(cx, &o, false);
        let (id, text, action) = cx.update(|cx| {
            let b = UpdateModel::global(cx).unwrap().read(cx).banner().unwrap();
            (b.id, b.text, b.action.map(|a| a.0))
        });
        assert_eq!(id, "banner-update-available");
        assert_eq!(text, "Coris 99.0.0 is available");
        assert_eq!(action.as_deref(), Some("Release notes"));
        assert_eq!(
            cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).hint()),
            "Coris 99.0.0 is available"
        );
    }

    #[gpui_kit::test]
    fn dismissed_hides_the_banner_for_24_hours(cx: &mut TestAppContext) {
        let o = open(cx);
        let clock = Rc::new(std::cell::Cell::new(1_000_000_i64));
        let c = clock.clone();
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, _| m.now = Rc::new(move || c.get()))
        });
        fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        set_kind(cx, InstallKind::Announce(updates::AnnounceReason::Other));
        check(cx, &o, false);
        assert_eq!(banner_id(cx), Some("banner-update-available"));
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.dismiss_banner(cx))
        });
        assert_eq!(banner_id(cx), None);
        clock.set(clock.get() + updates::DISMISS_MS - 1);
        assert_eq!(banner_id(cx), None);
        clock.set(clock.get() + 1);
        assert_eq!(banner_id(cx), Some("banner-update-available"));
    }

    #[gpui_kit::test]
    fn skip_deletes_the_ready_copy_and_survives_a_restart(cx: &mut TestAppContext) {
        let o = open(cx);
        ready_to_install(cx, &o.dir);
        let ready = cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).dir.ready());
        assert!(ready.exists());
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.skip_version(cx))
        });
        assert_eq!(state(cx), UpdateState::Idle);
        assert!(!ready.exists());
        // A new model over the same state database keeps the choice.
        cx.update(|cx| {
            let model = UpdateModel::global(cx).unwrap();
            let (store, dir) = {
                let m = model.read(cx);
                (m.store.clone(), m.dir.clone())
            };
            UpdateModel::install(store, dir, false, cx);
        });
        assert_eq!(record(cx).skipped.as_deref(), Some("1.1.0"));
        assert!(record(cx).suppresses("1.1.0", false));
    }

    #[gpui_kit::test]
    fn download_fetches_the_offer_that_waits_for_the_user(cx: &mut TestAppContext) {
        let o = open(cx);
        let fakes = fake(cx, Ok(json!([release("v99.0.0")]).to_string()));
        write_user(&o, cx, false);
        check(cx, &o, true);
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 0);
        cx.update(|cx| {
            UpdateModel::global(cx)
                .unwrap()
                .update(cx, |m, cx| m.download_offered(cx))
        });
        cx.run_until_parked();
        assert_eq!(fakes.downloads.load(Ordering::SeqCst), 1);
    }
}
