//! Finding a server's program and the copies Coris installed (`019`
//! research R7, `053` research R2–R4).
//!
//! Everything installed lives under `<data>/lsp/<package>/<version>/`,
//! once per machine (`053` FR-007). A version is installed into
//! `<version>.part/`, gets its `installed.json` last and is then renamed,
//! so only a complete copy is ever found (`contracts/install.md`).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use coris_settings::LspSettings;

use crate::defs::{BuiltIn, Package, Source};
use crate::installer::Origin;

pub mod github;
pub mod go;
pub mod node;
pub mod npm;

/// How long `<program> --version` may take before the program is passed
/// over (a rustup proxy without its component can hang on a prompt).
const VERSION_CHECK: Duration = Duration::from_secs(5);

/// The file that marks a version folder as complete.
pub const RECORD: &str = "installed.json";

/// What a version folder holds (data-model.md `Installed`, the install
/// record).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub package: String,
    pub version: String,
    /// npm packages and their versions.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packages: BTreeMap<String, String>,
    /// `machine` or the version of Coris's Node.js, for npm packages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<String>,
}

/// `<data>/lsp`, where installed servers live.
pub fn lsp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("lsp")
}

/// `<data>/lsp/<package>`.
pub fn package_dir(data_dir: &Path, package: Package) -> PathBuf {
    lsp_dir(data_dir).join(package.name())
}

/// A program's file name on this platform.
pub(crate) fn program_file(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    }
}

/// `PATH` as the environment the servers get holds it.
fn path_var(env: &[(OsString, OsString)]) -> Option<&OsString> {
    env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v)
}

/// The first file called `name` on `env`'s `PATH`.
pub fn find_on_path(name: &str, env: &[(OsString, OsString)]) -> Option<PathBuf> {
    let file = program_file(name);
    std::env::split_paths(path_var(env)?)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Whether `program --version` exits successfully in time.
pub fn answers_version(program: &Path, env: &[(OsString, OsString)]) -> bool {
    let Ok(mut child) = Command::new(program)
        .arg("--version")
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = Instant::now();
    while start.elapsed() < VERSION_CHECK {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return false,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// Orders `2026-12-14` dates and `0.10.0` versions alike: numbers as
/// numbers, part by part.
pub(crate) fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parts(a).cmp(&parts(b)).then_with(|| a.cmp(b))
}

/// Where `version` of `package` is installed before it is complete.
pub fn staging_dir(data_dir: &Path, package: Package, version: &str) -> PathBuf {
    package_dir(data_dir, package).join(format!("{version}.part"))
}

/// Writes `record` into `staging` and moves it to its version folder. A
/// folder already there (another Coris installed the same version at the
/// same moment) counts as done and `staging` is dropped.
pub fn finish(staging: &Path, record: &Record) -> Result<PathBuf, String> {
    let fail = |e: std::io::Error| {
        let _ = std::fs::remove_dir_all(staging);
        format!("could not finish the install: {e}")
    };
    let json = serde_json::to_vec_pretty(record).expect("a record serializes");
    std::fs::write(staging.join(RECORD), json).map_err(fail)?;
    let target = staging
        .parent()
        .expect("a staging folder has a parent")
        .join(&record.version);
    if target.join(RECORD).is_file() {
        let _ = std::fs::remove_dir_all(staging);
        return Ok(target);
    }
    match std::fs::rename(staging, &target) {
        Ok(()) => Ok(target),
        Err(_) if target.join(RECORD).is_file() => {
            let _ = std::fs::remove_dir_all(staging);
            Ok(target)
        }
        Err(e) => Err(fail(e)),
    }
}

/// The record of an installed version folder.
pub fn record(dir: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(dir.join(RECORD)).ok()?).ok()
}

/// The newest complete copy of `package`: its version and folder. A
/// folder of `019`, which has the program and no record, counts for
/// rust-analyzer and taplo.
pub fn installed(data_dir: &Path, package: Package) -> Option<(String, PathBuf)> {
    let legacy = matches!(package.source(), Source::GitHub);
    let mut versions: Vec<(String, PathBuf)> = std::fs::read_dir(package_dir(data_dir, package))
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(version, dir)| {
            !version.ends_with(".part")
                && (dir.join(RECORD).is_file()
                    || (legacy && dir.join(program_file(package.name())).is_file()))
        })
        .collect();
    versions.sort_by(|a, b| compare_versions(&a.0, &b.0));
    versions.pop()
}

/// Removes the `*.part` folders an install left when Coris quit during it.
pub fn remove_part_folders(data_dir: &Path) {
    fn walk(dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            if entry.file_name().to_string_lossy().ends_with(".part") {
                let _ = std::fs::remove_dir_all(entry.path());
            } else if depth > 0 {
                walk(&entry.path(), depth - 1);
            }
        }
    }
    // `<package>/<version>.part` and `runtimes/<runtime>/<version>.part`.
    walk(&lsp_dir(data_dir), 2);
}

/// Deletes every installed copy of `package`, and Coris's Node.js once
/// no npm package is left (`053` research R10).
pub fn uninstall(data_dir: &Path, package: Package) -> Result<(), String> {
    remove(&package_dir(data_dir, package))?;
    let npm_left = Package::ALL
        .into_iter()
        .any(|p| p.needs_node() && installed(data_dir, p).is_some());
    if package.needs_node() && !npm_left {
        remove(&node::runtime_dir(data_dir))?;
    }
    Ok(())
}

fn remove(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// One package found on the machine (data-model.md `Installed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub package: Package,
    /// Known for Coris's copy.
    pub version: Option<String>,
    /// Of Coris's copy.
    pub size_bytes: Option<u64>,
    pub origin: Origin,
    pub path: PathBuf,
}

/// The bytes of the files under `dir`, links not followed.
pub fn size_of(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(t) if t.is_dir() => size_of(&entry.path()),
            Ok(t) if t.is_file() => entry.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// Every package found, with where from (US4); slow, run it on a thread.
pub fn inventory(
    data_dir: &Path,
    settings: &LspSettings,
    env: &[(OsString, OsString)],
) -> Vec<Installed> {
    Package::ALL
        .into_iter()
        .filter_map(|package| {
            let row = |path: PathBuf, origin: Origin| Installed {
                package,
                version: None,
                size_bytes: None,
                origin,
                path,
            };
            let servers = package.servers();
            let set = servers.iter().find_map(|kind| {
                let path = PathBuf::from(settings.servers.get(kind.name())?.path.as_ref()?);
                path.is_file().then_some(path)
            });
            if let Some(path) = set {
                return Some(row(path, Origin::Setting));
            }
            let on_path = find_on_path(command_name(servers[0]), env).filter(|program| {
                !matches!(package.source(), Source::GitHub) || answers_version(program, env)
            });
            if let Some(path) = on_path {
                return Some(row(path, Origin::Path));
            }
            let (version, dir) = installed(data_dir, package)?;
            Some(Installed {
                package,
                version: Some(version),
                size_bytes: Some(size_of(&dir)),
                origin: Origin::Coris,
                path: dir,
            })
        })
        .collect()
}

/// How a catalogue server starts (`053` research R9).
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    /// Before the server's own arguments: an npm server's script.
    pub args: Vec<OsString>,
    /// `initializationOptions` the server needs.
    pub init_options: Option<serde_json::Value>,
    /// The version of Coris's copy it runs from, if it does.
    pub version: Option<String>,
}

impl Launch {
    fn program(program: PathBuf) -> Self {
        Self {
            program,
            args: Vec::new(),
            init_options: None,
            version: None,
        }
    }
}

/// The program a catalogue server is started as: its npm `bin` entry
/// (`pyright-langserver`), else its name.
fn command_name(kind: BuiltIn) -> &'static str {
    kind.npm_bin().map_or(kind.name(), |(_, bin)| bin)
}

/// How a catalogue server starts, without installing: the path set in
/// settings, else a program on the login `PATH`, else the copy Coris
/// installed (`<node> <script>` for npm servers).
pub fn launch(
    kind: BuiltIn,
    path_setting: Option<&str>,
    env: &[(OsString, OsString)],
    data_dir: &Path,
) -> Result<Launch, String> {
    if let Some(path) = path_setting {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(Launch::program(path))
        } else {
            Err(format!(
                "{} was not found at {}",
                kind.name(),
                path.display()
            ))
        };
    }
    let package = kind.package();
    let on_path = find_on_path(command_name(kind), env);
    // Only the GitHub servers answer `--version` without starting; a
    // rustup proxy without its component fails it.
    if let Some(found) = on_path
        && (!matches!(package.source(), Source::GitHub) || answers_version(&found, env))
    {
        return Ok(Launch::program(found));
    }
    let not_installed = || format!("{} is not installed", kind.name());
    let (version, dir) = installed(data_dir, package).ok_or_else(not_installed)?;
    let mut launch = match kind.npm_bin() {
        Some((npm_package, bin)) => {
            let script = npm::bin_script(&dir, npm_package, bin).ok_or_else(not_installed)?;
            let runtime = node::find(env, data_dir).ok_or_else(not_installed)?;
            let mut launch = Launch::program(runtime.node);
            launch.args.push(script.into_os_string());
            if kind == BuiltIn::TypeScript {
                let lib = dir.join("node_modules").join("typescript").join("lib");
                launch.init_options = Some(serde_json::json!({
                    "tsserver": { "path": lib.to_string_lossy() }
                }));
            }
            launch
        }
        None => {
            let program = dir.join(program_file(kind.name()));
            if !program.is_file() {
                return Err(not_installed());
            }
            Launch::program(program)
        }
    };
    launch.version = Some(version);
    Ok(launch)
}

/// Whether a day passed since the last update check of `package`.
pub fn check_due(data_dir: &Path, package: Package, now: std::time::SystemTime) -> bool {
    let file = package_dir(data_dir, package).join("checked");
    std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        // Checked "after" now (clocks differ by a little): not due.
        .map(|at| now.duration_since(at).unwrap_or_default())
        .is_none_or(|age| age >= Duration::from_secs(24 * 60 * 60))
}

/// Records an update check of `package` now.
pub fn mark_checked(data_dir: &Path, package: Package) {
    let dir = package_dir(data_dir, package);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("checked"), "");
    }
}

/// Removes the installed versions of `package` older than `kept` (after
/// the newer one started once, `019` US7 s4).
pub fn remove_older(data_dir: &Path, package: Package, kept: &str) {
    let Ok(entries) = std::fs::read_dir(package_dir(data_dir, package)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_dir())
            && !name.ends_with(".part")
            && compare_versions(&name, kept).is_lt()
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// After `running` started from Coris's copy: older copies go, and
/// whether an update check is due now, at most once a day and only while
/// downloads are allowed (`053` US2 s4); a due check is recorded.
pub fn begin_update(
    data_dir: &Path,
    package: Package,
    running: &str,
    allowed: bool,
    now: std::time::SystemTime,
) -> bool {
    remove_older(data_dir, package, running);
    if !allowed || !check_due(data_dir, package, now) {
        return false;
    }
    mark_checked(data_dir, package);
    true
}

/// Installs a newer version of `package` than `running`, if its source
/// has one; the next start uses it. Without Node.js or Go nothing is
/// checked.
pub fn update(
    data_dir: &Path,
    package: Package,
    running: &str,
    env: &[(OsString, OsString)],
) -> Result<(), String> {
    match package.source() {
        Source::GitHub => {
            let release = github::latest(package)?;
            if release.version != running {
                github::install(data_dir, package, &release)?;
            }
        }
        Source::Npm(names) => {
            let Some(runtime) = node::find(env, data_dir) else {
                return Ok(());
            };
            let version = npm_latest(data_dir, package, &runtime, env, names[0])?;
            if version != running {
                install_npm(data_dir, package, &runtime, env, &version)?;
            }
        }
        Source::Go(_) => {
            let Some(go) = go::find_go(env) else {
                return Ok(());
            };
            let version = go::latest(&go, env, &tool_dir(data_dir, package)?)?;
            if version != running {
                install_go(data_dir, &go, env, &version)?;
            }
        }
    }
    Ok(())
}

/// `<data>/lsp/<package>`, made: where npm and go run when no staging
/// folder exists yet, never a workspace folder (`contracts/install.md`).
pub(crate) fn tool_dir(data_dir: &Path, package: Package) -> Result<PathBuf, String> {
    let dir = package_dir(data_dir, package);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The newest version of the npm package `name` of `package`.
pub fn npm_latest(
    data_dir: &Path,
    package: Package,
    runtime: &node::NodeRuntime,
    env: &[(OsString, OsString)],
    name: &str,
) -> Result<String, String> {
    npm::latest(runtime, env, &tool_dir(data_dir, package)?, name)
}

/// A fresh staging folder for `version` of `package`.
fn fresh_staging(data_dir: &Path, package: Package, version: &str) -> Result<PathBuf, String> {
    let staging = staging_dir(data_dir, package, version);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    Ok(staging)
}

/// Installs `version` of the npm `package` (its first npm package at
/// `version`, the others beside it) with `runtime`; its folder.
pub fn install_npm(
    data_dir: &Path,
    package: Package,
    runtime: &node::NodeRuntime,
    env: &[(OsString, OsString)],
    version: &str,
) -> Result<PathBuf, String> {
    let Source::Npm(names) = package.source() else {
        return Err(format!("{} is not an npm package", package.name()));
    };
    let specs: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if i == 0 {
                format!("{name}@{version}")
            } else {
                (*name).to_owned()
            }
        })
        .collect();
    let staging = fresh_staging(data_dir, package, version)?;
    let packages = npm::install(runtime, env, &staging, &specs).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&staging);
    })?;
    finish(
        &staging,
        &Record {
            package: package.name().into(),
            version: version.into(),
            packages,
            runtime: Some(runtime.owned.clone().unwrap_or_else(|| "machine".into())),
        },
    )
}

/// Builds `version` of gopls with `go`; its folder.
pub fn install_go(
    data_dir: &Path,
    go: &Path,
    env: &[(OsString, OsString)],
    version: &str,
) -> Result<PathBuf, String> {
    let package = Package::Gopls;
    let staging = fresh_staging(data_dir, package, version)?;
    go::install(go, env, &staging, version).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&staging);
    })?;
    finish(
        &staging,
        &Record {
            package: package.name().into(),
            version: version.into(),
            ..Record::default()
        },
    )
}

#[cfg(test)]
mod staging_tests {
    use super::*;

    fn record(version: &str) -> Record {
        Record {
            package: "pyright".into(),
            version: version.into(),
            ..Record::default()
        }
    }

    #[test]
    fn only_a_finished_folder_counts_as_installed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let staging = staging_dir(data, Package::Pyright, "1.1.0");
        std::fs::create_dir_all(&staging).unwrap();
        assert!(
            installed(data, Package::Pyright).is_none(),
            ".part is not installed"
        );
        // A folder without its record is not either.
        std::fs::create_dir_all(package_dir(data, Package::Pyright).join("1.2.0")).unwrap();
        assert!(installed(data, Package::Pyright).is_none());

        let done = finish(&staging, &record("1.1.0")).unwrap();
        assert_eq!(done, package_dir(data, Package::Pyright).join("1.1.0"));
        assert!(!staging.exists());
        assert_eq!(super::record(&done).unwrap(), record("1.1.0"));
        assert_eq!(installed(data, Package::Pyright).unwrap().1, done);
    }

    #[test]
    fn a_version_already_there_counts_as_done() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        for _ in 0..2 {
            let staging = staging_dir(data, Package::Pyright, "1.1.0");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("x"), "").unwrap();
            let done = finish(&staging, &record("1.1.0")).unwrap();
            assert!(done.join("x").is_file());
            assert!(!staging.exists());
        }
    }

    #[test]
    fn a_folder_of_019_without_a_record_still_counts_for_github_servers() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let legacy = package_dir(data, Package::Taplo).join("0.10.0");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join(program_file("taplo")), "").unwrap();
        assert_eq!(installed(data, Package::Taplo).unwrap().1, legacy);
    }

    #[test]
    fn cleanup_removes_only_part_folders() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let kept = package_dir(data, Package::Yaml).join("1.0.0");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::create_dir_all(staging_dir(data, Package::Yaml, "1.1.0")).unwrap();
        let node = lsp_dir(data).join("runtimes/node/22.0.0.part");
        std::fs::create_dir_all(&node).unwrap();
        remove_part_folders(data);
        assert!(kept.is_dir());
        assert!(!staging_dir(data, Package::Yaml, "1.1.0").exists());
        assert!(!node.exists());
    }

    #[test]
    fn updates_are_checked_once_a_day_only_when_allowed_and_keep_the_running_copy() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        for version in ["1.0.0", "1.1.0"] {
            let staging = staging_dir(data, Package::Yaml, version);
            std::fs::create_dir_all(&staging).unwrap();
            finish(&staging, &record(version)).unwrap();
        }
        let now = std::time::SystemTime::now();
        assert!(!begin_update(data, Package::Yaml, "1.1.0", false, now));
        assert!(!package_dir(data, Package::Yaml).join("1.0.0").exists());
        assert!(package_dir(data, Package::Yaml).join("1.1.0").exists());
        assert!(begin_update(data, Package::Yaml, "1.1.0", true, now));
        assert!(!begin_update(data, Package::Yaml, "1.1.0", true, now));
        let tomorrow = now + Duration::from_secs(25 * 60 * 60);
        assert!(begin_update(data, Package::Yaml, "1.1.0", true, tomorrow));
        assert!(package_dir(data, Package::Yaml).join("1.1.0").exists());
    }

    #[test]
    fn uninstall_deletes_every_version() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let staging = staging_dir(data, Package::Yaml, "1.0.0");
        std::fs::create_dir_all(&staging).unwrap();
        finish(&staging, &record("1.0.0")).unwrap();
        uninstall(data, Package::Yaml).unwrap();
        assert!(!package_dir(data, Package::Yaml).exists());
        uninstall(data, Package::Yaml).unwrap();
    }

    #[test]
    fn the_size_is_summed_over_the_version_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("one"), [0; 10]).unwrap();
        std::fs::write(dir.path().join("a/two"), [0; 20]).unwrap();
        std::fs::write(dir.path().join("a/b/three"), [0; 30]).unwrap();
        assert_eq!(size_of(dir.path()), 60);
        assert_eq!(size_of(&dir.path().join("missing")), 0);
    }

    fn fake_install(data: &Path, package: Package, version: &str) -> PathBuf {
        let staging = staging_dir(data, package, version);
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::write(staging.join("server.js"), [0; 100]).unwrap();
        finish(
            &staging,
            &Record {
                package: package.name().into(),
                version: version.into(),
                ..Record::default()
            },
        )
        .unwrap()
    }

    #[test]
    fn node_is_kept_while_an_npm_package_remains() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        fake_install(data, Package::Pyright, "1.0.0");
        fake_install(data, Package::Yaml, "1.0.0");
        fake_install(data, Package::Taplo, "0.10.0");
        let node = node::runtime_dir(data).join(node::NODE_VERSION);
        std::fs::create_dir_all(&node).unwrap();

        uninstall(data, Package::Pyright).unwrap();
        assert!(node.is_dir(), "yaml still needs it");
        uninstall(data, Package::Taplo).unwrap();
        assert!(node.is_dir());
        uninstall(data, Package::Yaml).unwrap();
        assert!(!node.exists(), "no npm package left");
    }

    #[test]
    fn the_inventory_lists_corises_copies_with_version_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let folder = fake_install(data, Package::Yaml, "1.19.0");
        let rows = inventory(data, &LspSettings::default(), &[]);
        let size = size_of(&folder);
        assert!(size > 100);
        assert_eq!(
            rows,
            [Installed {
                package: Package::Yaml,
                version: Some("1.19.0".into()),
                size_bytes: Some(size),
                origin: Origin::Coris,
                path: folder,
            }]
        );
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn env_with_path(dir: &Path) -> Vec<(OsString, OsString)> {
        vec![("PATH".into(), dir.as_os_str().to_owned())]
    }

    #[test]
    fn the_setting_wins_then_path_then_installed() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let data = dir.path().join("data");
        std::fs::create_dir_all(&bin).unwrap();
        let env = env_with_path(&bin);

        assert_eq!(
            launch(BuiltIn::Taplo, None, &env, &data).unwrap_err(),
            "taplo is not installed"
        );

        let v1 = data.join("lsp/taplo/0.9.0");
        let v2 = data.join("lsp/taplo/0.10.0");
        std::fs::create_dir_all(&v1).unwrap();
        std::fs::create_dir_all(&v2).unwrap();
        script(&v1.join("taplo"), "exit 0");
        script(&v2.join("taplo"), "exit 0");
        // A partial install is never picked.
        std::fs::create_dir_all(data.join("lsp/taplo/0.11.0.part")).unwrap();
        script(&data.join("lsp/taplo/0.11.0.part/taplo"), "exit 0");
        assert_eq!(
            launch(BuiltIn::Taplo, None, &env, &data).unwrap().program,
            v2.join("taplo")
        );

        script(&bin.join("taplo"), "exit 0");
        assert_eq!(
            launch(BuiltIn::Taplo, None, &env, &data).unwrap().program,
            bin.join("taplo")
        );

        let own = dir.path().join("own-taplo");
        script(&own, "exit 0");
        assert_eq!(
            launch(BuiltIn::Taplo, Some(own.to_str().unwrap()), &env, &data)
                .unwrap()
                .program,
            own
        );
        assert!(launch(BuiltIn::Taplo, Some("/no/such"), &env, &data).is_err());
    }

    #[test]
    fn a_program_on_path_that_fails_version_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // A rustup proxy without the component.
        script(
            &bin.join("rust-analyzer"),
            "echo 'error: not installed' >&2; exit 1",
        );
        let env = env_with_path(&bin);
        assert!(launch(BuiltIn::RustAnalyzer, None, &env, &dir.path().join("d")).is_err());
    }

    #[test]
    fn versions_order_numerically() {
        assert!(compare_versions("0.10.0", "0.9.0").is_gt());
        assert!(compare_versions("2026-12-14", "2026-12-07").is_gt());
    }

    #[test]
    fn the_inventory_says_where_each_package_comes_from() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let data = dir.path().join("data");
        std::fs::create_dir_all(&bin).unwrap();
        // On PATH by its npm program name.
        script(&bin.join("pyright-langserver"), "exit 0");
        // Set in settings for one of the package's servers.
        let own = dir.path().join("own-css");
        script(&own, "exit 0");
        let mut settings = LspSettings::default();
        settings.servers.insert(
            "vscode-css-language-server".into(),
            coris_settings::LspServerSettings {
                enabled: true,
                path: Some(own.to_string_lossy().into_owned()),
                ..Default::default()
            },
        );
        let rows = inventory(&data, &settings, &env_with_path(&bin));
        let found: Vec<_> = rows
            .iter()
            .map(|r| (r.package, r.origin, r.path.clone(), r.version.clone()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    Package::Pyright,
                    Origin::Path,
                    bin.join("pyright-langserver"),
                    None
                ),
                (Package::VscodeLangservers, Origin::Setting, own, None),
            ]
        );
    }
}
