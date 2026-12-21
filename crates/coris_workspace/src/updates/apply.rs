//! Applying a verified update: the swap, the helper and its rollback
//! (`045` FR-006, research R8, contracts/update-helper.md). [`prepare`] runs
//! in Coris as it quits: it stages the new version next to the one it
//! replaces, copies the helper out and writes `pending.json`.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::{Downloaded, InstallKind, ReadyInfo, UpdateDir};

/// The swap cannot be prepared; nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ApplyError(pub String);

/// What the helper does once the swap is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApplyMode {
    /// "Restart to update": start the new version.
    Restart,
    /// A quit with the switch On: check the new version, start nothing.
    Quit,
}

/// `pending.json` (contracts/update-helper.md). All paths are absolute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub version: String,
    pub mode: ApplyMode,
    /// `mac-app` or `linux-app`.
    pub kind: String,
    pub target: PathBuf,
    pub staged: PathBuf,
    pub previous: PathBuf,
    pub launch: PathBuf,
    pub result: PathBuf,
}

/// The prefix of a staging folder next to the target; leftovers of a
/// cut-off swap are found by it (data-model.md, Leftovers).
pub const STAGING_PREFIX: &str = ".coris-update-";

impl UpdateDir {
    pub fn pending(&self) -> PathBuf {
        self.root.join("pending.json")
    }

    /// The copy of the running executable that performs the swap.
    pub fn helper(&self) -> PathBuf {
        self.root.join("helper")
    }

    pub fn result(&self) -> PathBuf {
        self.root.join("update-result.json")
    }

    pub fn lock(&self) -> PathBuf {
        self.root.join("swap.lock")
    }
}

/// Stages the ready update next to the running install, copies `exe` to
/// the helper's place and writes `pending.json`, whose path it returns. On
/// an error the staging folder is removed and nothing else is left.
pub fn prepare(
    dir: &UpdateDir,
    kind: &InstallKind,
    info: &ReadyInfo,
    files: &Downloaded,
    mode: ApplyMode,
    exe: &Path,
) -> Result<PathBuf, ApplyError> {
    let (Some(target), Some(kind_name)) = (kind.target(), kind.name()) else {
        return Err(ApplyError("this install does not update itself".into()));
    };
    if !info.belongs_to(kind) {
        return Err(ApplyError(
            "the ready update belongs to another install".into(),
        ));
    }
    let parent = target
        .parent()
        .ok_or_else(|| ApplyError(format!("{} has no folder", target.display())))?;
    let staging = parent.join(format!("{STAGING_PREFIX}{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let result = stage(kind, info, files, &staging).and_then(|(staged, launch)| {
        let pending = Pending {
            version: info.version.clone(),
            mode,
            kind: kind_name.to_owned(),
            target: target.to_path_buf(),
            staged,
            previous: with_suffix(target, ".previous"),
            launch,
            result: dir.result(),
        };
        write_helper_files(dir, &pending, exe)
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// Puts the new version in `staging`; returns it and the executable to
/// start once it has replaced the target.
fn stage(
    kind: &InstallKind,
    info: &ReadyInfo,
    files: &Downloaded,
    staging: &Path,
) -> Result<(PathBuf, PathBuf), ApplyError> {
    let io = |e: std::io::Error| ApplyError(format!("{}: {e}", staging.display()));
    std::fs::create_dir(staging).map_err(io)?;
    match kind {
        InstallKind::MacApp { bundle } => {
            let output = Command::new("ditto")
                .arg("-x")
                .arg("-k")
                .arg(&files.asset)
                .arg(staging)
                .output()
                .map_err(|e| ApplyError(format!("ditto: {e}")))?;
            if !output.status.success() {
                return Err(ApplyError(format!(
                    "the update could not be unpacked: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            let staged = single_app(staging)?;
            let plist = std::fs::read_to_string(staged.join("Contents/Info.plist"))
                .map_err(|_| ApplyError("the update has no Info.plist".into()))?;
            let version = plist_string(&plist, "CFBundleVersion");
            if version != Some(info.version.as_str()) {
                return Err(ApplyError(format!(
                    "the update is version {}, not {}",
                    version.unwrap_or("unknown"),
                    info.version
                )));
            }
            let exe = plist_string(&plist, "CFBundleExecutable")
                .ok_or_else(|| ApplyError("the update names no executable".into()))?;
            Ok((staged, bundle.join("Contents/MacOS").join(exe)))
        }
        InstallKind::LinuxApp { folder } => {
            let file = std::fs::File::open(&files.asset).map_err(io)?;
            tar::Archive::new(flate2::read::GzDecoder::new(file))
                .unpack(staging)
                .map_err(|e| ApplyError(format!("the update could not be unpacked: {e}")))?;
            let names: Vec<_> = std::fs::read_dir(staging)
                .map_err(io)?
                .filter_map(|entry| Some(entry.ok()?.file_name()))
                .collect();
            if names != ["coris.app"] {
                return Err(ApplyError("the update is not one coris.app folder".into()));
            }
            let staged = staging.join("coris.app");
            let program = staged.join("bin").join("coris");
            if !is_executable(&program) {
                return Err(ApplyError("the update has no bin/coris".into()));
            }
            let reported = reported_version(&program, WATCH)
                .map_err(|e| ApplyError(format!("the update did not start: {e}")))?;
            if reported != format!("coris {}", info.version) {
                return Err(ApplyError(format!(
                    "the update is version {}, not {}",
                    reported.strip_prefix("coris ").unwrap_or(&reported),
                    info.version
                )));
            }
            Ok((staged, folder.join("bin").join("coris")))
        }
        InstallKind::Announce(_) => Err(ApplyError("this install does not update itself".into())),
    }
}

/// The one `.app` an unpacked release holds.
fn single_app(staging: &Path) -> Result<PathBuf, ApplyError> {
    let apps: Vec<PathBuf> = std::fs::read_dir(staging)
        .map_err(|e| ApplyError(e.to_string()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
        .collect();
    match <[PathBuf; 1]>::try_from(apps) {
        Ok([app]) => Ok(app),
        Err(_) => Err(ApplyError("the update does not hold one app".into())),
    }
}

/// The `<string>` after `<key>{key}</key>` in an XML property list, as
/// `package-macos.sh` writes it.
fn plist_string<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let value = after.trim_start().strip_prefix("<string>")?;
    Some(value.split_once("</string>")?.0.trim())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

fn write_helper_files(
    dir: &UpdateDir,
    pending: &Pending,
    exe: &Path,
) -> Result<PathBuf, ApplyError> {
    let io = |e: std::io::Error| ApplyError(format!("{}: {e}", dir.root.display()));
    std::fs::create_dir_all(&dir.root).map_err(io)?;
    let helper = dir.helper();
    let _ = std::fs::remove_file(&helper);
    std::fs::copy(exe, &helper).map_err(io)?;
    make_executable(&helper).map_err(io)?;
    let json = serde_json::to_vec_pretty(pending).map_err(|e| ApplyError(e.to_string()))?;
    std::fs::write(dir.pending(), json).map_err(io)?;
    Ok(dir.pending())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// `update-result.json`: what the helper did, read once by the next start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateResult {
    pub version: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The system refused a rename (macOS App Management); the ready
    /// update is kept.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub refused: bool,
}

/// The argument of a start by the helper (contracts/update-helper.md): an
/// argument, not a variable, so the terminals and agents of that run do not
/// inherit it.
pub const AFTER_UPDATE_ARG: &str = "--after-update";

/// How long the helper watches a restarted app, and waits for `--version`.
const WATCH: Duration = Duration::from_secs(10);

/// `coris --update-helper <pending.json>`: waits for Coris to exit (end of
/// file on stdin), swaps, checks the new version and rolls back when it
/// fails (contracts/update-helper.md, Steps).
pub fn run_helper(pending: &Path) {
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    helper_steps(pending, WATCH);
}

fn helper_steps(pending_path: &Path, watch: Duration) {
    let Some(pending) = std::fs::read(pending_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Pending>(&bytes).ok())
    else {
        let _ = std::fs::remove_file(pending_path);
        return;
    };
    let lock = pending_path.with_file_name("swap.lock");
    let restart = pending.mode == ApplyMode::Restart;
    match swap(&pending, &lock) {
        Err(error) => {
            let refused = error.kind() == std::io::ErrorKind::PermissionDenied;
            write_result(
                &pending,
                Some(format!("the update could not be put in place: {error}")),
                refused,
            );
            if restart {
                let _ = start(&pending.launch, false);
            }
        }
        Ok(()) => match check_new(&pending, watch) {
            Ok(()) => {
                let _ = std::fs::remove_dir_all(&pending.previous);
                let _ = std::fs::remove_file(&pending.previous);
                write_result(&pending, None, false);
            }
            Err(reason) => {
                roll_back(&pending);
                write_result(&pending, Some(reason), false);
                if restart {
                    let _ = start(&pending.launch, true);
                }
            }
        },
    }
    // Its own copy: a running program's file can be removed on macOS and
    // Linux, and nothing needs it until the next update copies it again.
    let _ = std::fs::remove_file(pending_path.with_file_name("helper"));
    let _ = std::fs::remove_file(pending_path);
}

/// The two renames under `swap.lock`; on an error the first is undone.
fn swap(pending: &Pending, lock: &Path) -> std::io::Result<()> {
    std::fs::write(lock, b"")?;
    let result = std::fs::rename(&pending.target, &pending.previous).and_then(|()| {
        std::fs::rename(&pending.staged, &pending.target).inspect_err(|_| {
            let _ = std::fs::rename(&pending.previous, &pending.target);
        })
    });
    let _ = std::fs::remove_file(lock);
    if result.is_ok()
        && let Some(staging) = pending.staged.parent()
    {
        let _ = std::fs::remove_dir(staging);
    }
    result
}

/// Mode `restart`: the new app runs, or exits cleanly, for `watch`. Mode
/// `quit`: `launch --version` names the offered version.
fn check_new(pending: &Pending, watch: Duration) -> Result<(), String> {
    match pending.mode {
        ApplyMode::Restart => {
            let mut child = start(&pending.launch, true)
                .map_err(|e| format!("the new version did not start: {e}"))?;
            let end = Instant::now() + watch;
            while Instant::now() < end {
                match child.try_wait() {
                    Ok(Some(status)) if status.success() => return Ok(()),
                    Ok(Some(status)) => {
                        return Err(format!("the new version exited with {status}"));
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(())
        }
        ApplyMode::Quit => {
            let out = reported_version(&pending.launch, watch)?;
            if out == format!("coris {}", pending.version) {
                Ok(())
            } else {
                Err(format!("the new version reported \"{out}\""))
            }
        }
    }
}

/// What `exe --version` prints, trimmed, within `wait`.
fn reported_version(exe: &Path, wait: Duration) -> Result<String, String> {
    let mut child = Command::new(exe)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("the new version did not start: {e}"))?;
    let end = Instant::now() + wait;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the new version did not answer".into());
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if status.success() {
        Ok(out.trim().to_owned())
    } else {
        Err(format!("the new version reported \"{}\"", out.trim()))
    }
}

/// The failed copy aside, the previous one back, the failed copy deleted.
fn roll_back(pending: &Pending) {
    let failed = with_suffix(&pending.target, ".failed");
    let _ = std::fs::rename(&pending.target, &failed);
    let _ = std::fs::rename(&pending.previous, &pending.target);
    let _ = std::fs::remove_dir_all(&failed);
    let _ = std::fs::remove_file(&failed);
}

/// Starts `launch` detached from the helper's input and output.
fn start(launch: &Path, after_update: bool) -> std::io::Result<std::process::Child> {
    let mut command = Command::new(launch);
    if after_update {
        command.arg(AFTER_UPDATE_ARG);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn write_result(pending: &Pending, reason: Option<String>, refused: bool) {
    let result = UpdateResult {
        version: pending.version.clone(),
        ok: reason.is_none(),
        reason,
        refused,
    };
    if let Ok(json) = serde_json::to_vec_pretty(&result) {
        let _ = std::fs::write(&pending.result, json);
    }
}

/// How long a helper counts as at work after writing `pending.json`.
const HELPER_AT_WORK: Duration = Duration::from_secs(30);

/// At start, unless a helper is at work (`pending.json` younger than 30 s):
/// removes what a cut-off swap left (data-model.md, Leftovers). A target
/// renamed away and never replaced is put back first. The caller skips this
/// on a start by the helper (`--after-update`).
pub fn clean_leftovers(dir: &UpdateDir, target: Option<&Path>) {
    if age(&dir.pending()).is_some_and(|age| age < HELPER_AT_WORK) {
        return;
    }
    for path in [dir.pending(), dir.lock(), dir.helper()] {
        let _ = std::fs::remove_file(path);
    }
    let Some(target) = target else {
        return;
    };
    let previous = with_suffix(target, ".previous");
    if !target.exists() && previous.exists() {
        let _ = std::fs::rename(&previous, target);
    }
    for path in [previous, with_suffix(target, ".failed")] {
        remove_any(&path);
    }
    let Some(entries) = target.parent().and_then(|p| std::fs::read_dir(p).ok()) else {
        return;
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(STAGING_PREFIX)
        {
            remove_any(&entry.path());
        }
    }
}

fn remove_any(path: &Path) {
    if std::fs::remove_dir_all(path).is_err() {
        let _ = std::fs::remove_file(path);
    }
}

fn age(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(
        SystemTime::now()
            .duration_since(modified)
            .unwrap_or_default(),
    )
}

/// At start: what the helper of the last swap did, read once (the file is
/// deleted).
pub fn take_result(dir: &UpdateDir) -> Option<UpdateResult> {
    let bytes = std::fs::read(dir.result()).ok()?;
    let _ = std::fs::remove_file(dir.result());
    serde_json::from_slice(&bytes).ok()
}

/// At start: while a helper renames (a `swap.lock` younger than 30 s),
/// wait up to 5 s for it to finish (spec Edge Cases).
pub fn wait_for_swap(dir: &UpdateDir) {
    wait_for_lock(&dir.lock(), Duration::from_secs(5), Duration::from_secs(30));
}

fn wait_for_lock(lock: &Path, wait: Duration, stale: Duration) {
    let fresh = |lock: &Path| age(lock).is_some_and(|age| age < stale);
    let end = Instant::now() + wait;
    while fresh(lock) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(kind: &InstallKind, asset: &str) -> ReadyInfo {
        ReadyInfo {
            version: "1.1.0".into(),
            asset: asset.into(),
            sha256: "00".into(),
            kind: kind.name().unwrap().into(),
            target: kind.target().unwrap().to_path_buf(),
            page_url: String::new(),
        }
    }

    fn files(dir: &Path, asset: &Path) -> Downloaded {
        Downloaded {
            asset: asset.to_path_buf(),
            asset_name: asset.file_name().unwrap().to_string_lossy().into(),
            sums: dir.join("SHA256SUMS.txt"),
            signature: dir.join("SHA256SUMS.txt.minisig"),
        }
    }

    /// A data folder, an install folder and a stand-in for the running
    /// executable.
    fn setup() -> (tempfile::TempDir, UpdateDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let data = UpdateDir::new(&root.path().join("data"));
        let apps = root.path().join("apps");
        std::fs::create_dir_all(&apps).unwrap();
        let exe = root.path().join("running-coris");
        std::fs::write(&exe, b"helper binary").unwrap();
        (root, data, apps, exe)
    }

    fn staging_folders(apps: &Path) -> usize {
        std::fs::read_dir(apps)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(STAGING_PREFIX)
            })
            .count()
    }

    /// A release tarball at `<root>/<name>` holding `entries` (path, body;
    /// a body starting with `#!` is executable).
    fn tarball(root: &Path, name: &str, entries: &[(&str, &str)]) -> PathBuf {
        let path = root.join(name);
        let gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&path).unwrap(),
            flate2::Compression::fast(),
        );
        let mut tar = tar::Builder::new(gz);
        for (entry, body) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(if body.starts_with("#!") { 0o755 } else { 0o644 });
            header.set_cksum();
            tar.append_data(&mut header, entry, body.as_bytes())
                .unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
        path
    }

    fn release(root: &Path, reported: &str) -> PathBuf {
        tarball(
            root,
            "coris-1.1.0-linux-x86_64.tar.gz",
            &[
                (
                    "coris.app/bin/coris",
                    &format!("#!/bin/sh\necho 'coris {reported}'\n"),
                ),
                ("coris.app/LICENSE", "license"),
            ],
        )
    }

    fn linux_app(apps: &Path) -> InstallKind {
        let folder = apps.join("coris.app");
        std::fs::create_dir_all(folder.join("bin")).unwrap();
        std::fs::write(folder.join("bin/coris"), b"old").unwrap();
        InstallKind::LinuxApp { folder }
    }

    #[cfg(unix)]
    #[test]
    fn a_linux_app_is_unpacked_next_to_the_old_one() {
        let (root, data, apps, exe) = setup();
        let kind = linux_app(&apps);
        let asset = release(root.path(), "1.1.0");
        let info = ready(&kind, "coris-1.1.0-linux-x86_64.tar.gz");
        let path = prepare(
            &data,
            &kind,
            &info,
            &files(root.path(), &asset),
            ApplyMode::Quit,
            &exe,
        )
        .unwrap();

        let pending: Pending = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(pending.mode, ApplyMode::Quit);
        assert_eq!(pending.kind, "linux-app");
        assert_eq!(pending.target, apps.join("coris.app"));
        assert_eq!(pending.launch, apps.join("coris.app/bin/coris"));
        assert_eq!(pending.previous, apps.join("coris.app.previous"));
        assert_eq!(pending.result, data.result());
        assert_eq!(pending.staged.file_name().unwrap(), "coris.app");
        assert_eq!(pending.staged.parent().unwrap().parent().unwrap(), apps);
        assert_eq!(
            std::fs::read(pending.staged.join("LICENSE")).unwrap(),
            b"license"
        );
        assert!(is_executable(&pending.staged.join("bin/coris")));
        assert_eq!(
            std::fs::read(apps.join("coris.app/bin/coris")).unwrap(),
            b"old"
        );
        assert_eq!(std::fs::read(data.helper()).unwrap(), b"helper binary");
        assert!(is_executable(&data.helper()));
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(json["mode"], "quit");
    }

    #[cfg(unix)]
    #[test]
    fn a_linux_update_that_is_not_one_coris_app_is_refused() {
        let script = "#!/bin/sh\necho 'coris 1.1.0'\n";
        let cases: [(&str, Vec<(&str, &str)>); 5] = [
            (
                "two top entries",
                vec![("coris.app/bin/coris", script), ("other/x", "x")],
            ),
            ("another top folder", vec![("coris/bin/coris", script)]),
            ("no bin/coris", vec![("coris.app/LICENSE", "license")]),
            ("not executable", vec![("coris.app/bin/coris", "echo")]),
            (
                "another version",
                vec![("coris.app/bin/coris", "#!/bin/sh\necho 'coris 1.0.9'\n")],
            ),
        ];
        for (case, entries) in cases {
            let (root, data, apps, exe) = setup();
            let kind = linux_app(&apps);
            let asset = tarball(root.path(), "coris-1.1.0-linux-x86_64.tar.gz", &entries);
            let info = ready(&kind, "coris-1.1.0-linux-x86_64.tar.gz");
            let err = prepare(
                &data,
                &kind,
                &info,
                &files(root.path(), &asset),
                ApplyMode::Restart,
                &exe,
            )
            .unwrap_err();
            if case == "another version" {
                assert!(err.0.contains("1.0.9"), "{err}");
            }
            assert_eq!(staging_folders(&apps), 0, "{case}");
            assert!(!data.pending().exists(), "{case}");
            assert_eq!(
                std::fs::read(apps.join("coris.app/bin/coris")).unwrap(),
                b"old"
            );
        }
    }

    #[test]
    fn another_installs_update_is_not_staged() {
        let (root, data, apps, exe) = setup();
        let kind = linux_app(&apps);
        let other = InstallKind::LinuxApp {
            folder: root.path().join("coris.app"),
        };
        let asset = release(root.path(), "1.1.0");
        let info = ready(&other, "coris-1.1.0-linux-x86_64.tar.gz");
        let files = files(root.path(), &asset);
        assert!(prepare(&data, &kind, &info, &files, ApplyMode::Restart, &exe).is_err());
        let announce = InstallKind::Announce(super::super::AnnounceReason::Other);
        assert!(prepare(&data, &announce, &info, &files, ApplyMode::Restart, &exe).is_err());
        assert_eq!(staging_folders(&apps), 0);
        assert!(!data.pending().exists());
    }

    #[test]
    fn a_failed_stage_leaves_nothing() {
        let (root, data, apps, exe) = setup();
        let kind = linux_app(&apps);
        let info = ready(&kind, "missing.tar.gz");
        let files = files(root.path(), &root.path().join("missing.tar.gz"));
        assert!(prepare(&data, &kind, &info, &files, ApplyMode::Restart, &exe).is_err());
        assert_eq!(staging_folders(&apps), 0);
        assert!(!data.pending().exists());
    }

    #[test]
    fn plist_strings_are_read_as_package_macos_writes_them() {
        let plist = "<dict>\n  <key>CFBundleExecutable</key><string>coris</string>\n  \
                     <key>CFBundleVersion</key>\n  <string>1.1.0</string>\n</dict>";
        assert_eq!(plist_string(plist, "CFBundleExecutable"), Some("coris"));
        assert_eq!(plist_string(plist, "CFBundleVersion"), Some("1.1.0"));
        assert_eq!(plist_string(plist, "CFBundleName"), None);
    }

    #[cfg(target_os = "macos")]
    fn zipped_app(root: &Path, version: &str) -> PathBuf {
        let build = root.join(format!("build-{version}"));
        let app = build.join("Coris.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/MacOS/coris"), version).unwrap();
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<plist><dict>\n  <key>CFBundleExecutable</key><string>coris</string>\n  \
                 <key>CFBundleVersion</key><string>{version}</string>\n</dict></plist>"
            ),
        )
        .unwrap();
        let zip = root.join(format!("coris-{version}-macos.zip"));
        let status = Command::new("ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip)
            .status()
            .unwrap();
        assert!(status.success());
        zip
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_app_is_unpacked_next_to_the_old_one() {
        let (root, data, apps, exe) = setup();
        let kind = InstallKind::MacApp {
            bundle: apps.join("My Coris.app"),
        };
        let zip = zipped_app(root.path(), "1.1.0");
        let info = ready(&kind, "coris-1.1.0-macos.zip");
        let path = prepare(
            &data,
            &kind,
            &info,
            &files(root.path(), &zip),
            ApplyMode::Restart,
            &exe,
        )
        .unwrap();
        let pending: Pending = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(pending.kind, "mac-app");
        assert_eq!(pending.mode, ApplyMode::Restart);
        assert_eq!(pending.staged.file_name().unwrap(), "Coris.app");
        assert_eq!(pending.staged.parent().unwrap().parent().unwrap(), apps);
        assert_eq!(
            std::fs::read(pending.staged.join("Contents/MacOS/coris")).unwrap(),
            b"1.1.0"
        );
        assert_eq!(
            pending.launch,
            apps.join("My Coris.app/Contents/MacOS/coris")
        );
        assert_eq!(pending.previous, apps.join("My Coris.app.previous"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_app_of_another_version_is_refused() {
        let (root, data, apps, exe) = setup();
        let kind = InstallKind::MacApp {
            bundle: apps.join("Coris.app"),
        };
        let zip = zipped_app(root.path(), "1.0.9");
        let info = ready(&kind, "coris-1.0.9-macos.zip");
        let err = prepare(
            &data,
            &kind,
            &info,
            &files(root.path(), &zip),
            ApplyMode::Restart,
            &exe,
        )
        .unwrap_err();
        assert!(err.0.contains("1.0.9"), "{err}");
        assert_eq!(staging_folders(&apps), 0);
        assert!(!data.pending().exists());
    }

    /// The helper's world: an old and a staged "app" (shell scripts that
    /// note each start in `log`), and `pending.json`.
    #[cfg(unix)]
    struct Swap {
        _root: tempfile::TempDir,
        dir: UpdateDir,
        apps: PathBuf,
        pending: Pending,
        log: PathBuf,
    }

    #[cfg(unix)]
    fn swap_world(mode: ApplyMode, new_body: &str) -> Swap {
        let root = tempfile::tempdir().unwrap();
        let dir = UpdateDir::new(&root.path().join("data"));
        std::fs::create_dir_all(&dir.root).unwrap();
        let apps = root.path().join("apps");
        let staging = apps.join(format!("{STAGING_PREFIX}1"));
        std::fs::create_dir_all(&staging).unwrap();
        let log = root.path().join("log");
        let script = |path: &Path, body: &str| {
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            make_executable(path).unwrap();
        };
        // The target is a coris.app folder, as on Linux; a macOS bundle
        // is a folder too.
        let target = apps.join("coris.app");
        let staged = staging.join("coris.app");
        std::fs::create_dir_all(target.join("bin")).unwrap();
        std::fs::create_dir_all(staged.join("bin")).unwrap();
        let log_line = |who: &str| format!("echo \"{who} $1\" >> '{}'", log.display());
        script(&target.join("bin/coris"), &log_line("old"));
        script(
            &staged.join("bin/coris"),
            &format!("{}\n{new_body}", log_line("new")),
        );
        let pending = Pending {
            version: "1.1.0".into(),
            mode,
            kind: "linux-app".into(),
            target: target.clone(),
            staged,
            previous: apps.join("coris.app.previous"),
            launch: target.join("bin/coris"),
            result: dir.result(),
        };
        std::fs::write(dir.pending(), serde_json::to_vec(&pending).unwrap()).unwrap();
        std::fs::write(dir.helper(), b"helper binary").unwrap();
        Swap {
            _root: root,
            dir,
            apps,
            pending,
            log,
        }
    }

    #[cfg(unix)]
    impl Swap {
        fn run(&self) {
            helper_steps(&self.dir.pending(), Duration::from_secs(3));
            assert!(!self.dir.pending().exists());
            assert!(!self.dir.lock().exists());
            assert!(!self.dir.helper().exists(), "the helper removes its copy");
            assert!(!self.pending.previous.exists());
            assert!(!self.apps.join("coris.app.failed").exists());
        }

        fn result(&self) -> UpdateResult {
            serde_json::from_slice(&std::fs::read(self.dir.result()).unwrap()).unwrap()
        }

        /// Whether the target is the new version.
        fn replaced(&self) -> bool {
            std::fs::read_to_string(self.pending.target.join("bin/coris"))
                .unwrap()
                .contains("new")
        }

        /// The starts noted in the log, waiting a little for detached ones.
        fn starts(&self, expected: usize) -> Vec<String> {
            let end = Instant::now() + Duration::from_secs(3);
            loop {
                let text = std::fs::read_to_string(&self.log).unwrap_or_default();
                let lines: Vec<String> = text.lines().map(str::to_owned).collect();
                if lines.len() >= expected || Instant::now() > end {
                    return lines;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_new_app_that_stays_running_replaces_the_old_one() {
        let world = swap_world(ApplyMode::Restart, "sleep 5");
        world.run();
        assert!(world.replaced());
        assert_eq!(
            world.result(),
            UpdateResult {
                version: "1.1.0".into(),
                ok: true,
                reason: None,
                refused: false,
            }
        );
        assert!(!world.pending.staged.parent().unwrap().exists());
        assert_eq!(world.starts(1), ["new --after-update"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_app_that_exits_cleanly_is_kept() {
        let world = swap_world(ApplyMode::Restart, "exit 0");
        world.run();
        assert!(world.replaced());
        assert!(world.result().ok);
        assert_eq!(world.starts(1), ["new --after-update"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_new_app_that_fails_at_once_is_rolled_back() {
        let world = swap_world(ApplyMode::Restart, "exit 3");
        world.run();
        assert!(!world.replaced());
        let result = world.result();
        assert!(!result.ok && !result.refused);
        assert!(result.reason.unwrap().contains("exited"));
        assert_eq!(
            world.starts(2),
            ["new --after-update", "old --after-update"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_half_done_swap_is_undone_and_the_old_app_starts() {
        let world = swap_world(ApplyMode::Restart, "");
        std::fs::remove_dir_all(&world.pending.staged).unwrap();
        world.run();
        assert!(world.pending.target.exists() && !world.replaced());
        let result = world.result();
        assert!(!result.ok && !result.refused);
        assert_eq!(world.starts(1), ["old "]);
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_rename_is_reported_as_refused() {
        use std::os::unix::fs::PermissionsExt;
        let world = swap_world(ApplyMode::Quit, "");
        let read_only = std::fs::Permissions::from_mode(0o555);
        std::fs::set_permissions(&world.apps, read_only).unwrap();
        world.run();
        std::fs::set_permissions(&world.apps, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(!world.replaced());
        let result = world.result();
        assert!(!result.ok && result.refused, "{result:?}");
        assert!(world.starts(0).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_quit_apply_with_the_right_version_starts_nothing() {
        let world = swap_world(
            ApplyMode::Quit,
            "[ \"$1\" = --version ] && echo 'coris 1.1.0'",
        );
        world.run();
        assert!(world.replaced());
        assert!(world.result().ok);
        assert_eq!(world.starts(1), ["new --version"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_quit_apply_with_the_wrong_version_is_rolled_back() {
        let world = swap_world(
            ApplyMode::Quit,
            "[ \"$1\" = --version ] && echo 'coris 1.0.0'",
        );
        world.run();
        assert!(!world.replaced());
        let result = world.result();
        assert!(!result.ok);
        assert!(result.reason.unwrap().contains("coris 1.0.0"));
        assert_eq!(world.starts(1), ["new --version"]);
    }

    #[test]
    fn a_start_waits_for_a_fresh_lock_and_not_for_a_stale_one() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join("swap.lock");
        let wait = Duration::from_millis(300);
        let stale = Duration::from_secs(30);

        let started = Instant::now();
        wait_for_lock(&lock, wait, stale);
        assert!(started.elapsed() < wait, "no lock, no wait");

        std::fs::write(&lock, b"").unwrap();
        let started = Instant::now();
        wait_for_lock(&lock, wait, stale);
        assert!(started.elapsed() >= wait, "a fresh lock is waited for");

        let old = SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&lock)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let started = Instant::now();
        wait_for_lock(&lock, wait, stale);
        assert!(started.elapsed() < wait, "a stale lock is not");
    }

    fn aged(path: &Path, seconds: u64) {
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(seconds))
            .unwrap();
    }

    /// An install folder with what a swap leaves, and `pending.json`.
    fn leftovers() -> (tempfile::TempDir, UpdateDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = UpdateDir::new(&root.path().join("data"));
        std::fs::create_dir_all(&dir.root).unwrap();
        let apps = root.path().join("apps");
        std::fs::create_dir_all(apps.join(format!("{STAGING_PREFIX}7/Coris.app"))).unwrap();
        std::fs::create_dir_all(apps.join("Coris.app.previous")).unwrap();
        std::fs::create_dir_all(apps.join("Coris.app.failed")).unwrap();
        std::fs::create_dir_all(apps.join("Coris.app")).unwrap();
        std::fs::create_dir_all(apps.join("Other.app")).unwrap();
        std::fs::write(dir.pending(), b"{}").unwrap();
        std::fs::write(dir.lock(), b"").unwrap();
        std::fs::write(dir.helper(), b"helper binary").unwrap();
        (root, dir, apps)
    }

    fn names(apps: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(apps)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_cut_off_swap_is_cleaned() {
        let (_root, dir, apps) = leftovers();
        aged(&dir.pending(), 60);
        clean_leftovers(&dir, Some(&apps.join("Coris.app")));
        assert_eq!(names(&apps), ["Coris.app", "Other.app"]);
        assert!(!dir.pending().exists() && !dir.lock().exists());
        assert!(!dir.helper().exists());
    }

    #[test]
    fn a_helper_at_work_is_left_alone() {
        let (_root, dir, apps) = leftovers();
        let before = names(&apps);
        clean_leftovers(&dir, Some(&apps.join("Coris.app")));
        assert_eq!(names(&apps), before);
        assert!(dir.pending().exists() && dir.helper().exists());
    }

    #[test]
    fn a_target_renamed_away_is_put_back() {
        let (_root, dir, apps) = leftovers();
        aged(&dir.pending(), 60);
        std::fs::remove_dir(apps.join("Coris.app")).unwrap();
        std::fs::write(apps.join("Coris.app.previous/marker"), b"old").unwrap();
        clean_leftovers(&dir, Some(&apps.join("Coris.app")));
        assert!(apps.join("Coris.app/marker").exists());
        assert_eq!(names(&apps), ["Coris.app", "Other.app"]);
    }

    #[test]
    fn with_no_target_only_the_helper_files_go() {
        let (_root, dir, apps) = leftovers();
        let before = names(&apps);
        aged(&dir.pending(), 60);
        clean_leftovers(&dir, None);
        assert!(!dir.pending().exists() && !dir.lock().exists());
        assert_eq!(names(&apps), before);
    }
}
