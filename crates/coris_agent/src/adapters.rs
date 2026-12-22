//! The versions of the built-in agents' adapters (`061`): which are
//! installed under `<data>/agents/<id>/<version>/`, which one is used, what
//! the npm registry offers, and the install and cleanup of those folders.
//! The version a recipe pins is the minimum and the way back. Everything is
//! found by file checks; only [`install`] runs a program, on the user's
//! click.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub use semver::Version;
use serde::{Deserialize, Serialize};

use crate::registry::{candidates, is_executable};
use crate::{AgentEntry, Command, CommandLookup, InstallRecipe, Via};

/// The time between two automatic checks of one adapter (FR-009).
const CHECK_EVERY_MS: i64 = 24 * 60 * 60 * 1000;

/// One adapter Coris installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledAdapter {
    pub version: Version,
    /// The npm prefix: `<id>/<version>`, or `<id>` for the layout before
    /// `061`.
    pub dir: PathBuf,
    pub program: PathBuf,
}

/// What Coris remembers of one built-in's adapter, in the state database.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdapterState {
    /// The last check that got an answer, in ms since the epoch.
    pub checked_at: Option<i64>,
    /// The newest final release at that check.
    pub latest: Option<Version>,
    /// The version the user left with "Use pinned version".
    pub declined: Option<Version>,
}

/// Where a built-in's adapter comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterSource {
    Managed(Version),
    /// On `PATH`; the version when its package could be read.
    Path(Option<Version>),
    /// Fetched by `npx` at the pinned version.
    Npx,
    Missing,
}

/// A built-in's adapter as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub package: String,
    pub pin: Version,
    pub source: AdapterSource,
}

impl AdapterInfo {
    /// None for a user's agent, also one that replaces a built-in.
    pub fn of(entry: &AgentEntry, lookup: &CommandLookup) -> Option<Self> {
        let recipe = entry.definition.install.as_ref()?;
        let source = match entry.acp() {
            None => AdapterSource::Missing,
            Some(acp) => match acp.via {
                Via::Managed => {
                    AdapterSource::Managed(lookup.managed(&entry.definition.id, recipe)?.version)
                }
                Via::Path => AdapterSource::Path(path_version(&acp.program, &recipe.npm_package)),
                Via::Npx => AdapterSource::Npx,
            },
        };
        Some(Self {
            package: recipe.npm_package.clone(),
            pin: recipe.pin(),
            source,
        })
    }

    /// The version Coris decides on: its own install, or the pin `npx`
    /// fetches. An adapter on `PATH` is the user's.
    pub fn current(&self) -> Option<&Version> {
        match &self.source {
            AdapterSource::Managed(version) => Some(version),
            AdapterSource::Npx => Some(&self.pin),
            AdapterSource::Path(_) | AdapterSource::Missing => None,
        }
    }

    /// The newer release to offer: newer than the one in use and than the
    /// one the user went back from.
    pub fn offer(&self, state: &AdapterState) -> Option<Version> {
        let latest = state.latest.as_ref()?;
        (latest > self.current()? && state.declined.as_ref().is_none_or(|d| latest > d))
            .then(|| latest.clone())
    }

    /// The managed version when it is above the pin.
    pub fn above_pin(&self) -> Option<&Version> {
        match &self.source {
            AdapterSource::Managed(version) if *version > self.pin => Some(version),
            _ => None,
        }
    }
}

/// The versions installed for `id`, oldest first.
pub fn installed(agents_dir: &Path, id: &str, recipe: &InstallRecipe) -> Vec<InstalledAdapter> {
    let root = agents_dir.join(id);
    let mut found: Vec<InstalledAdapter> = version_dirs(&root)
        .into_iter()
        .filter_map(|(version, dir)| read(&dir, recipe).filter(|a| a.version == version))
        .collect();
    if let Some(old) = read(&root, recipe)
        && found.iter().all(|a| a.version != old.version)
    {
        found.push(old);
    }
    found.sort_by(|a, b| a.version.cmp(&b.version));
    found
}

/// The version to use: the highest that is at least the pin and not
/// declined. The pin itself cannot be declined.
pub fn active<'a>(
    installed: &'a [InstalledAdapter],
    pin: &Version,
    declined: Option<&Version>,
) -> Option<&'a InstalledAdapter> {
    installed
        .iter()
        .filter(|a| a.version >= *pin && (a.version == *pin || declined != Some(&a.version)))
        .max_by(|a, b| a.version.cmp(&b.version))
}

fn version_dirs(root: &Path) -> Vec<(Version, PathBuf)> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((Version::parse(e.file_name().to_str()?).ok()?, e.path())))
        .collect()
}

/// The adapter in the npm prefix `dir`.
fn read(dir: &Path, recipe: &InstallRecipe) -> Option<InstalledAdapter> {
    let modules = dir.join("node_modules");
    let version = package_version(
        &modules.join(&recipe.npm_package).join("package.json"),
        &recipe.npm_package,
    )?;
    let bin = modules.join(".bin");
    let program = candidates(&recipe.bin)
        .into_iter()
        .map(|name| bin.join(name))
        .find(|p| is_executable(p))?;
    Some(InstalledAdapter {
        version,
        dir: dir.to_path_buf(),
        program,
    })
}

/// The version in `file` when it is the `package.json` of `package`.
fn package_version(file: &Path, package: &str) -> Option<Version> {
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    if json.get("name")?.as_str()? != package {
        return None;
    }
    Version::parse(json.get("version")?.as_str()?).ok()
}

/// The version of a program found on `PATH`, from the package its file
/// belongs to. The program is not run (research R5).
pub fn path_version(program: &Path, package: &str) -> Option<Version> {
    let file = program.canonicalize().ok()?;
    file.ancestors()
        .skip(1)
        .find_map(|dir| package_version(&dir.join("package.json"), package))
}

/// The npm prefix a managed `program` was started from, or None for a
/// program outside `agents_dir`.
pub fn managed_dir(agents_dir: &Path, program: &Path) -> Option<PathBuf> {
    // <dir>/node_modules/.bin/<bin>
    program
        .starts_with(agents_dir)
        .then(|| program.ancestors().nth(3).map(Path::to_path_buf))?
}

/// The automatic check of an adapter is due. A clock set back makes it due.
pub fn check_due(state: &AdapterState, now_ms: i64) -> bool {
    state
        .checked_at
        .is_none_or(|at| now_ms < at || now_ms - at >= CHECK_EVERY_MS)
}

/// Asks the npm registry for the newest release of `package`, through the
/// `curl` CLI. Blocks for up to 10 s.
pub fn fetch_latest(package: &str) -> Result<Option<Version>, String> {
    parse_latest(&fetch(&dist_tags_url(package))?)
}

fn dist_tags_url(package: &str) -> String {
    format!(
        "https://registry.npmjs.org/-/package/{}/dist-tags",
        package.replace('/', "%2f")
    )
}

const CURL_ARGS: [&str; 5] = [
    "-fsSL",
    "--max-time",
    "10",
    "-H",
    "Accept: application/json",
];

fn fetch(url: &str) -> Result<String, String> {
    let output = std::process::Command::new("curl")
        .args(CURL_ARGS)
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => "curl was not found".to_owned(),
            _ => e.to_string(),
        })?;
    if output.status.success() {
        return String::from_utf8(output.stdout).map_err(|e| e.to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stderr.lines().last().unwrap_or("no reply").trim();
    Err(line.strip_prefix("curl: ").unwrap_or(line).to_owned())
}

/// The final release the `latest` tag names. A missing tag, a version that
/// is not semantic and a pre-release are no release to offer.
fn parse_latest(json: &str) -> Result<Option<Version>, String> {
    let tags: serde_json::Value =
        serde_json::from_str(json).map_err(|_| "the npm registry sent no JSON".to_owned())?;
    Ok(tags
        .get("latest")
        .and_then(|v| v.as_str())
        .and_then(|v| Version::parse(v).ok())
        .filter(|v| v.pre.is_empty()))
}

/// Where `version` is installed before it is complete: the folder for the
/// `npm` call of [`install`].
pub fn part_dir(agents_dir: &Path, id: &str, version: &Version) -> PathBuf {
    agents_dir.join(id).join(format!(".{version}.part"))
}

/// The `npm install` of `version` into the npm prefix `into`.
pub fn install_command(recipe: &InstallRecipe, version: &Version, into: &Path) -> Command {
    Command {
        program: "npm".into(),
        args: vec![
            "install".into(),
            "--prefix".into(),
            into.display().to_string(),
            format!("{}@{version}", recipe.npm_package),
            "--no-audit".into(),
            "--no-fund".into(),
        ],
        resume: None,
    }
}

/// Installs `version` of `id`'s adapter beside the others and switches it
/// in with one rename, so a failure leaves them as they were (FR-004).
/// `command` is the `npm` call for [`part_dir`]. Blocks; `Err` holds the
/// last lines of npm's output.
pub fn install(
    agents_dir: &Path,
    id: &str,
    recipe: &InstallRecipe,
    version: &Version,
    env: &[(OsString, OsString)],
    command: &Command,
) -> Result<(), String> {
    let target = agents_dir.join(id).join(version.to_string());
    if read(&target, recipe).is_some_and(|a| a.version == *version) {
        return Ok(());
    }
    let part = part_dir(agents_dir, id, version);
    let result = remove(&part)
        .and_then(|()| std::fs::create_dir_all(&part))
        .map_err(|e| e.to_string())
        .and_then(|()| run(command, env, &part))
        .and_then(|()| match read(&part, recipe) {
            Some(a) if a.version == *version => Ok(()),
            _ => Err(format!(
                "npm did not install {} {version}",
                recipe.npm_package
            )),
        })
        // A folder there is not a usable install: it was checked above.
        .and_then(|()| {
            remove(&target)
                .and_then(|()| std::fs::rename(&part, &target))
                .map_err(|e| e.to_string())
        });
    if result.is_err() {
        let _ = remove(&part);
    }
    result
}

fn remove(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn run(command: &Command, env: &[(OsString, OsString)], dir: &Path) -> Result<(), String> {
    let output = std::process::Command::new(&command.program)
        .args(&command.args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{}: {e}", command.program))?;
    if output.status.success() {
        return Ok(());
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(6)..].join("\n");
    Err(if tail.is_empty() {
        format!("npm exited with {}", output.status)
    } else {
        tail
    })
}

/// Takes every version of `id` but the active one out of use, except the
/// folders in `in_use`, and returns what is left to delete (FR-013). The
/// rename is quick and makes a half-deleted folder impossible to start;
/// deleting `node_modules` takes a while and belongs on a thread.
pub fn retire(
    agents_dir: &Path,
    id: &str,
    recipe: &InstallRecipe,
    declined: Option<&Version>,
    in_use: &[PathBuf],
) -> Vec<PathBuf> {
    let root = agents_dir.join(id);
    let installed = installed(agents_dir, id, recipe);
    let Some(active) = active(&installed, &recipe.pin(), declined) else {
        return Vec::new();
    };
    let mut unused: Vec<PathBuf> = version_dirs(&root)
        .into_iter()
        .map(|(_, dir)| dir)
        .filter(|dir| *dir != active.dir && !in_use.contains(dir))
        .collect();
    if active.dir != root && !in_use.contains(&root) {
        unused.push(root.join("node_modules"));
        for file in ["package.json", "package-lock.json"] {
            let _ = std::fs::remove_file(root.join(file));
        }
    }
    unused
        .into_iter()
        .filter_map(|dir| {
            let name = dir.file_name()?.to_str()?;
            let old = root.join(format!(".{name}.old"));
            // A failure is tried again at the next cleanup.
            std::fs::rename(&dir, &old).ok().map(|()| old)
        })
        .collect()
}

/// What a cut-off install or delete left behind. Only for the start of
/// Coris: an install at work looks the same.
pub fn leftovers(agents_dir: &Path, id: &str) -> Vec<PathBuf> {
    std::fs::read_dir(agents_dir.join(id))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name().to_str().is_some_and(|n| {
                n.starts_with('.') && (n.ends_with(".part") || n.ends_with(".old"))
            })
        })
        .map(|e| e.path())
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::fake_adapter;
    use crate::{Registry, builtin_agents};

    const ID: &str = "claude-code";

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn recipe(pin: &str) -> InstallRecipe {
        InstallRecipe {
            npm_package: "@scope/adapter".into(),
            version: pin.into(),
            bin: "adapter".into(),
        }
    }

    fn put(agents: &Path, version: &str) -> PathBuf {
        let dir = agents.join(ID).join(version);
        fake_adapter(&dir, &recipe("1.0.0"), version);
        dir
    }

    fn versions(agents: &Path) -> Vec<String> {
        installed(agents, ID, &recipe("1.0.0"))
            .iter()
            .map(|a| a.version.to_string())
            .collect()
    }

    fn state(latest: &str, declined: Option<&str>) -> AdapterState {
        AdapterState {
            checked_at: Some(1),
            latest: Some(v(latest)),
            declined: declined.map(v),
        }
    }

    #[test]
    fn the_builtin_pins_are_versions() {
        for agent in builtin_agents() {
            agent.install.unwrap().pin();
        }
    }

    #[test]
    fn installed_reads_versioned_folders_and_the_old_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path();
        assert!(versions(agents).is_empty());
        put(agents, "1.10.0");
        put(agents, "1.9.0");
        fake_adapter(&agents.join(ID), &recipe("1.0.0"), "1.2.0");
        assert_eq!(versions(agents), ["1.2.0", "1.9.0", "1.10.0"]);
    }

    #[test]
    fn installed_skips_what_cannot_be_used() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path();
        let root = agents.join(ID);
        // Cut off, another package, another version than the folder's name.
        fake_adapter(&root.join(".1.1.0.part"), &recipe("1.0.0"), "1.1.0");
        let other = InstallRecipe {
            npm_package: "other".into(),
            ..recipe("1.0.0")
        };
        fake_adapter(&root.join("1.2.0"), &other, "1.2.0");
        fake_adapter(&root.join("1.3.0"), &recipe("1.0.0"), "1.3.1");
        // No program, and one that is not executable.
        let gone = put(agents, "1.4.0");
        std::fs::remove_file(gone.join("node_modules/.bin/adapter")).unwrap();
        let plain = put(agents, "1.5.0").join("node_modules/.bin/adapter");
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&plain, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(versions(agents).is_empty());
    }

    #[test]
    fn active_is_the_highest_allowed_version() {
        let tmp = tempfile::tempdir().unwrap();
        for version in ["0.9.0", "0.10.0", "0.11.0"] {
            put(tmp.path(), version);
        }
        let all = installed(tmp.path(), ID, &recipe("0.9.0"));
        let pick = |pin: &str, declined: Option<&str>| {
            active(&all, &v(pin), declined.map(v).as_ref()).map(|a| a.version.to_string())
        };
        assert_eq!(pick("0.9.0", None).unwrap(), "0.11.0");
        assert_eq!(pick("0.9.0", Some("0.11.0")).unwrap(), "0.10.0");
        assert_eq!(pick("0.12.0", None), None);
        // A newer Coris pins the version once declined.
        assert_eq!(pick("0.11.0", Some("0.11.0")).unwrap(), "0.11.0");
    }

    #[test]
    fn an_offer_is_newer_than_the_one_in_use_and_the_declined_one() {
        let info = |source| AdapterInfo {
            package: "p".into(),
            pin: v("0.9.0"),
            source,
        };
        let managed = info(AdapterSource::Managed(v("0.9.5")));
        assert_eq!(managed.offer(&state("0.10.0", None)), Some(v("0.10.0")));
        assert_eq!(managed.offer(&state("0.9.5", None)), None);
        assert_eq!(managed.offer(&state("0.9.4", None)), None);
        assert_eq!(managed.offer(&state("0.10.0", Some("0.10.0"))), None);
        assert_eq!(
            managed.offer(&state("0.10.1", Some("0.10.0"))),
            Some(v("0.10.1"))
        );
        assert_eq!(managed.offer(&AdapterState::default()), None);
        // `npx` stands at the pin; an adapter on PATH is the user's.
        let npx = info(AdapterSource::Npx);
        assert_eq!(npx.offer(&state("0.9.1", None)), Some(v("0.9.1")));
        assert_eq!(npx.offer(&state("0.9.0", None)), None);
        let path = info(AdapterSource::Path(Some(v("0.9.0"))));
        assert_eq!(path.offer(&state("0.10.0", None)), None);
        assert_eq!(managed.above_pin(), Some(&v("0.9.5")));
        assert_eq!(info(AdapterSource::Managed(v("0.9.0"))).above_pin(), None);
        assert_eq!(npx.above_pin(), None);
    }

    #[test]
    fn the_state_survives_json_and_missing_fields() {
        let full = state("1.2.3", Some("1.2.0"));
        let json = serde_json::to_string(&full).unwrap();
        assert_eq!(serde_json::from_str::<AdapterState>(&json).unwrap(), full);
        assert_eq!(
            serde_json::from_str::<AdapterState>("{}").unwrap(),
            AdapterState::default()
        );
    }

    #[test]
    fn a_check_is_due_once_a_day() {
        let at = |checked_at| AdapterState {
            checked_at,
            ..Default::default()
        };
        assert!(check_due(&at(None), 0));
        assert!(!check_due(&at(Some(1_000)), 1_000 + CHECK_EVERY_MS - 1));
        assert!(check_due(&at(Some(1_000)), 1_000 + CHECK_EVERY_MS));
        assert!(check_due(&at(Some(1_000)), 999));
    }

    #[test]
    fn the_latest_tag_is_read_and_pre_releases_are_not_offered() {
        assert_eq!(
            parse_latest(r#"{"latest":"0.119.0","preview":"0.120.0-preview.1"}"#),
            Ok(Some(v("0.119.0")))
        );
        assert_eq!(parse_latest(r#"{"latest":"0.120.0-preview.1"}"#), Ok(None));
        assert_eq!(parse_latest(r#"{"latest":"newest"}"#), Ok(None));
        assert_eq!(parse_latest(r#"{"beta":"1.0.0"}"#), Ok(None));
        assert!(parse_latest("<html>").is_err());
    }

    #[test]
    fn the_request_names_the_package_and_nothing_of_the_user() {
        assert_eq!(
            dist_tags_url("@scope/adapter"),
            "https://registry.npmjs.org/-/package/@scope%2fadapter/dist-tags"
        );
        let args = CURL_ARGS.join(" ").to_lowercase();
        assert!(!args.contains("authorization") && !args.contains("cookie"));
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("tags.json");
        assert!(fetch(&format!("file://{}", file.display())).is_err());
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(fetch(&format!("file://{}", file.display())).unwrap(), "{}");
    }

    /// Runs an install whose `npm` is `script`, in the folder npm would use.
    fn install_with(agents: &Path, version: &str, script: &str) -> Result<(), String> {
        let command = Command::new("/bin/sh", &["-c", script]);
        let env = vec![("PATH".into(), "/bin:/usr/bin".into())];
        install(agents, ID, &recipe("1.0.0"), &v(version), &env, &command)
    }

    /// A script that leaves what `npm install` of `version` leaves.
    fn npm(version: &str) -> String {
        format!(
            "mkdir -p node_modules/@scope/adapter node_modules/.bin && \
             echo '{{\"name\":\"@scope/adapter\",\"version\":\"{version}\"}}' \
             > node_modules/@scope/adapter/package.json && \
             echo > node_modules/.bin/adapter && chmod +x node_modules/.bin/adapter"
        )
    }

    #[test]
    fn an_install_is_switched_in_once_complete() {
        let tmp = tempfile::tempdir().unwrap();
        // A cut-off try of the same version is no obstacle.
        let part = part_dir(tmp.path(), ID, &v("1.1.0"));
        std::fs::create_dir_all(part.join("node_modules/junk")).unwrap();
        install_with(tmp.path(), "1.1.0", &npm("1.1.0")).unwrap();
        assert_eq!(versions(tmp.path()), ["1.1.0"]);
        assert!(!part.exists());
        assert!(!tmp.path().join(ID).join("1.1.0/node_modules/junk").exists());
        // Installed already: npm does not run.
        install_with(tmp.path(), "1.1.0", "exit 1").unwrap();
    }

    #[test]
    fn a_failed_install_leaves_the_others_as_they_were() {
        let tmp = tempfile::tempdir().unwrap();
        put(tmp.path(), "1.0.0");
        let error = install_with(tmp.path(), "1.1.0", "echo npm ERR! 404 >&2; exit 1");
        assert_eq!(error.unwrap_err(), "npm ERR! 404");
        let wrong = install_with(tmp.path(), "1.1.0", &npm("1.0.5")).unwrap_err();
        assert!(wrong.contains("did not install"), "{wrong}");
        assert_eq!(versions(tmp.path()), ["1.0.0"]);
        assert!(leftovers(tmp.path(), ID).is_empty());
    }

    #[test]
    fn the_npm_call_names_the_version_and_the_folder() {
        let command = install_command(&recipe("1.0.0"), &v("1.1.0"), Path::new("/data/part"));
        assert_eq!(command.program, "npm");
        assert_eq!(
            command.args[..4],
            ["install", "--prefix", "/data/part", "@scope/adapter@1.1.0"]
        );
    }

    #[test]
    fn retire_keeps_the_active_version_and_those_in_use() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path();
        let recipe = recipe("1.0.0");
        let pin = put(agents, "1.0.0");
        let used = put(agents, "1.1.0");
        put(agents, "1.2.0");
        let gone = retire(agents, ID, &recipe, None, std::slice::from_ref(&used));
        assert_eq!(gone, [agents.join(ID).join(".1.0.0.old")]);
        assert!(!pin.exists());
        assert_eq!(versions(agents), ["1.1.0", "1.2.0"]);
        assert_eq!(leftovers(agents, ID), gone);
        // Its process ended.
        retire(agents, ID, &recipe, None, &[]);
        assert_eq!(versions(agents), ["1.2.0"]);
        // After "Use pinned version" the declined one goes.
        put(agents, "1.0.0");
        std::fs::remove_dir_all(agents.join(ID).join(".1.0.0.old")).unwrap();
        retire(agents, ID, &recipe, Some(&v("1.2.0")), &[]);
        assert_eq!(versions(agents), ["1.0.0"]);
    }

    #[test]
    fn retire_removes_the_old_layout_only_once_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path();
        let root = agents.join(ID);
        fake_adapter(&root, &recipe("1.0.0"), "1.0.0");
        assert!(retire(agents, ID, &recipe("1.0.0"), None, &[]).is_empty());
        // Below the pin: nothing is active, so nothing is deleted.
        assert!(retire(agents, ID, &recipe("2.0.0"), None, &[]).is_empty());
        assert_eq!(versions(agents), ["1.0.0"]);
        put(agents, "1.1.0");
        let used = std::slice::from_ref(&root);
        assert!(retire(agents, ID, &recipe("1.0.0"), None, used).is_empty());
        assert_eq!(retire(agents, ID, &recipe("1.0.0"), None, &[]).len(), 1);
        assert_eq!(versions(agents), ["1.1.0"]);
        assert!(!root.join("node_modules").exists());
    }

    #[test]
    fn a_folder_that_cannot_be_retired_is_left_for_the_next_time() {
        let tmp = tempfile::tempdir().unwrap();
        put(tmp.path(), "1.0.0");
        put(tmp.path(), "1.1.0");
        // Still being deleted from the last time.
        std::fs::create_dir_all(tmp.path().join(ID).join(".1.0.0.old/x")).unwrap();
        assert!(retire(tmp.path(), ID, &recipe("1.0.0"), None, &[]).is_empty());
        assert_eq!(versions(tmp.path()), ["1.0.0", "1.1.0"]);
    }

    #[test]
    fn the_version_on_path_comes_from_its_package() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("lib");
        fake_adapter(&prefix, &recipe("1.0.0"), "1.4.0");
        // As `npm -g`: a link in `bin` to a file inside the package.
        let main = prefix.join("node_modules/@scope/adapter/dist/index.js");
        std::fs::create_dir_all(main.parent().unwrap()).unwrap();
        std::fs::write(&main, "").unwrap();
        let link = tmp.path().join("adapter");
        std::os::unix::fs::symlink(&main, &link).unwrap();
        assert_eq!(path_version(&link, "@scope/adapter"), Some(v("1.4.0")));
        assert_eq!(path_version(&link, "other"), None);
        let script = tmp.path().join("script");
        std::fs::write(&script, "").unwrap();
        assert_eq!(path_version(&script, "@scope/adapter"), None);
    }

    #[test]
    fn the_info_names_where_each_builtin_comes_from() {
        let tmp = tempfile::tempdir().unwrap();
        let agents = tmp.path().join("agents");
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let env = vec![("PATH".into(), bin.clone().into_os_string())];
        let lookup = CommandLookup::new(&env, agents.clone());
        let source = || {
            let (registry, _) = Registry::new(builtin_agents(), vec![], &lookup);
            AdapterInfo::of(registry.get(ID).unwrap(), &lookup)
                .unwrap()
                .source
        };
        let program = |name: &str| {
            fake_adapter(
                &tmp.path().join("x"),
                &InstallRecipe {
                    bin: name.into(),
                    ..recipe("1.0.0")
                },
                "1.0.0",
            );
            std::fs::copy(
                tmp.path().join("x/node_modules/.bin").join(name),
                bin.join(name),
            )
            .unwrap();
        };
        assert_eq!(source(), AdapterSource::Missing);
        program("npx");
        assert_eq!(source(), AdapterSource::Npx);
        program("claude-agent-acp");
        assert_eq!(source(), AdapterSource::Path(None));
        let builtin = builtin_agents()[0].install.clone().unwrap();
        let dir = agents.join(ID).join("99.0.0");
        fake_adapter(&dir, &builtin, "99.0.0");
        assert_eq!(source(), AdapterSource::Managed(v("99.0.0")));
        let started = lookup.managed(ID, &builtin).unwrap().program;
        assert_eq!(managed_dir(&agents, &started), Some(dir));
        assert_eq!(managed_dir(&agents, &bin.join("npx")), None);
    }
}
