//! The Node.js runtime of npm language servers (`053` research R3): the
//! machine's `node` 20 or newer with its `npm`, else a pinned Node.js Coris
//! downloads once, checked against digests it ships.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::install::github::{Release, is_sha256, target};
use crate::install::{RECORD, Record, compare_versions, find_on_path, finish, lsp_dir};

/// The oldest machine Node.js the servers run on.
const MIN_MAJOR: u64 = 20;

/// The Node.js Coris downloads when the machine has none.
pub const NODE_VERSION: &str = "22.24.0";
/// From `https://nodejs.org/dist/v22.24.0/SHASUMS256.txt`.
const NODE_ASSETS: [(&str, u64, &str); 4] = [
    (
        "darwin-arm64",
        50_034_294,
        "3c50870c74752340f1413be9b5005f1b1d71dbbe8e1a890a9425568614a75b5b",
    ),
    (
        "darwin-x64",
        51_311_203,
        "c31d8e8e0312aa534472f9bbc08745cc00df11ec32038a29a52c34a486478741",
    ),
    (
        "linux-arm64",
        56_725_471,
        "c43161714546e5d65752727747aa2cec49248b03429bc26d406a8c1b097cee85",
    ),
    (
        "linux-x64",
        56_917_695,
        "041b90ba23e6cdf953295aa9eb437e4eba1e161eb492d52b63c1860ae428a463",
    ),
];

/// How npm is run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Npm {
    /// The machine's `npm`.
    Program(PathBuf),
    /// `npm-cli.js` of Coris's Node.js, run with its `node`.
    Cli(PathBuf),
}

/// A Node.js to install and run npm servers with (data-model.md `Runtime`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRuntime {
    pub node: PathBuf,
    pub npm: Npm,
    /// Downloaded by Coris: its version; `None` for the machine's.
    pub owned: Option<String>,
}

impl NodeRuntime {
    /// A command running npm with `env`, nothing else inherited.
    pub fn npm(&self, env: &[(OsString, OsString)]) -> Command {
        let mut command = match &self.npm {
            Npm::Program(npm) => Command::new(npm),
            Npm::Cli(cli) => {
                let mut command = Command::new(&self.node);
                command.arg(cli);
                command
            }
        };
        command
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null());
        command
    }
}

/// `<data>/lsp/runtimes/node`.
pub fn runtime_dir(data_dir: &Path) -> PathBuf {
    lsp_dir(data_dir).join("runtimes").join("node")
}

/// The major version in `node --version`'s answer (`v22.1.0`).
fn major(answer: &str) -> Option<u64> {
    answer
        .trim()
        .strip_prefix('v')?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// The machine's `node`, if it is recent enough and has an `npm`.
fn machine(env: &[(OsString, OsString)]) -> Option<NodeRuntime> {
    let node = find_on_path("node", env)?;
    let output = Command::new(&node)
        .arg("--version")
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() || major(&String::from_utf8_lossy(&output.stdout))? < MIN_MAJOR {
        return None;
    }
    let npm = node
        .parent()
        .map(|dir| dir.join(crate::install::program_file("npm")))
        .filter(|p| p.is_file())
        .or_else(|| find_on_path("npm", env))?;
    Some(NodeRuntime {
        node,
        npm: Npm::Program(npm),
        owned: None,
    })
}

/// The newest complete Node.js Coris downloaded.
pub fn installed(data_dir: &Path) -> Option<(String, PathBuf)> {
    let mut versions: Vec<(String, PathBuf)> = std::fs::read_dir(runtime_dir(data_dir))
        .ok()?
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(v, dir)| !v.ends_with(".part") && dir.join(RECORD).is_file())
        .collect();
    versions.sort_by(|a, b| compare_versions(&a.0, &b.0));
    versions.pop()
}

fn owned(data_dir: &Path) -> Option<NodeRuntime> {
    let (version, dir) = installed(data_dir)?;
    let node = if cfg!(windows) {
        dir.join("node.exe")
    } else {
        dir.join("bin").join("node")
    };
    let cli = if cfg!(windows) {
        dir.join("node_modules")
    } else {
        dir.join("lib").join("node_modules")
    }
    .join("npm")
    .join("bin")
    .join("npm-cli.js");
    (node.is_file() && cli.is_file()).then_some(NodeRuntime {
        node,
        npm: Npm::Cli(cli),
        owned: Some(version),
    })
}

/// The Node.js npm servers use: the machine's first, else Coris's.
pub fn find(env: &[(OsString, OsString)], data_dir: &Path) -> Option<NodeRuntime> {
    machine(env).or_else(|| owned(data_dir))
}

/// The pinned Node.js for this machine, with Coris's checksum.
pub fn release() -> Result<Release, String> {
    let (arch, os) = target().ok_or("Node.js is not available for this platform")?;
    let arch = if arch == "aarch64" { "arm64" } else { "x64" };
    let name = format!("{os}-{arch}");
    let (_, size, sha256) = NODE_ASSETS
        .iter()
        .find(|(t, _, _)| *t == name)
        .ok_or("Node.js is not available for this platform")?;
    Ok(Release {
        version: NODE_VERSION.into(),
        asset_url: format!(
            "https://nodejs.org/dist/v{NODE_VERSION}/node-v{NODE_VERSION}-{name}.tar.gz"
        ),
        size: *size,
        sha256: (*sha256).into(),
    })
}

/// Where the download of `release` goes, for its progress.
pub fn download_path(data_dir: &Path, release: &Release) -> PathBuf {
    runtime_dir(data_dir)
        .join(format!("{}.part", release.version))
        .join("node.tar.gz")
}

/// Bytes received of the download of `release`, and its size.
pub fn download_progress(data_dir: &Path, release: &Release) -> (u64, u64) {
    coris_workspace::updates::progress(&download_path(data_dir, release), release.size)
}

/// Downloads `release`, checks it and unpacks it into place; nothing of
/// it is left on failure.
pub fn install(data_dir: &Path, release: &Release) -> Result<PathBuf, String> {
    let tarball = download_path(data_dir, release);
    let staging = tarball.parent().expect("a staging folder").to_path_buf();
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let result = (|| {
        coris_workspace::updates::asset(&release.asset_url, &tarball, release.size)
            .map_err(|e| e.0)?;
        let sha256 = coris_workspace::updates::sha256_file(&tarball).map_err(|e| e.to_string())?;
        if !is_sha256(&release.sha256) || sha256 != release.sha256 {
            return Err("the download did not match its checksum".to_owned());
        }
        unpack(&tarball, &staging)?;
        std::fs::remove_file(&tarball).map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("could not install Node.js: {e}"));
    }
    finish(
        &staging,
        &Record {
            package: "node".into(),
            version: release.version.clone(),
            ..Record::default()
        },
    )
}

/// The path without its first component (`node-v22…/`), or an error when
/// it would land outside the folder.
fn inside(path: &Path) -> Result<Option<PathBuf>, String> {
    let mut parts = path.components();
    let mut rest = PathBuf::new();
    match parts.next() {
        Some(Component::Normal(_)) => {}
        Some(Component::CurDir) => return inside(parts.as_path()),
        None => return Ok(None),
        _ => return Err(format!("{} is outside the archive", path.display())),
    }
    for part in parts {
        match part {
            Component::Normal(p) => rest.push(p),
            Component::CurDir => {}
            _ => return Err(format!("{} is outside the archive", path.display())),
        }
    }
    Ok((!rest.as_os_str().is_empty()).then_some(rest))
}

/// Whether a link at `at` (inside the folder) pointing to `target` stays
/// inside it.
fn link_inside(at: &Path, target: &Path) -> bool {
    if target.is_absolute() {
        return false;
    }
    let mut depth: i64 = at.components().count() as i64 - 1;
    for part in target.components() {
        match part {
            Component::ParentDir => depth -= 1,
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            _ => return false,
        }
        if depth < 0 {
            return false;
        }
    }
    true
}

/// Unpacks a `.tar.gz` into `dir`, refusing entries or links that would
/// land outside it.
fn unpack(tarball: &Path, dir: &Path) -> Result<(), String> {
    let file = std::fs::File::open(tarball).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let Some(rest) = inside(&path)? else {
            continue;
        };
        if let Some(link) = entry.link_name().map_err(|e| e.to_string())?
            && !link_inside(&rest, &link)
        {
            return Err(format!("{} links outside the archive", path.display()));
        }
        let dest = dir.join(&rest);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        entry.unpack(&dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_digests_are_sha256_for_every_target() {
        for (target, size, sha256) in NODE_ASSETS {
            assert!(is_sha256(sha256), "{target}");
            assert!(size > 0);
        }
        if target().is_some() {
            assert!(release().unwrap().asset_url.ends_with(".tar.gz"));
        }
    }

    #[test]
    fn versions_and_paths_are_read_carefully() {
        assert_eq!(major("v22.24.0\n"), Some(22));
        assert_eq!(major("18.0.0"), None);
        assert_eq!(
            inside(Path::new("node-v22/bin/node")).unwrap(),
            Some(PathBuf::from("bin/node"))
        );
        assert_eq!(inside(Path::new("node-v22/")).unwrap(), None);
        assert!(inside(Path::new("node-v22/../../etc/passwd")).is_err());
        assert!(inside(Path::new("/etc/passwd")).is_err());
        assert!(link_inside(
            Path::new("bin/npm"),
            Path::new("../lib/node_modules/npm/bin/npm-cli.js")
        ));
        assert!(!link_inside(Path::new("bin/npm"), Path::new("../../x")));
        assert!(!link_inside(Path::new("bin/npm"), Path::new("/usr/bin/x")));
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    fn script(path: &Path, body: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn env(dir: &Path) -> Vec<(OsString, OsString)> {
        vec![("PATH".into(), dir.as_os_str().to_owned())]
    }

    /// A `.tar.gz` of `entries` (path, content) and its release.
    fn tarball(dir: &Path, entries: &[(&str, &[u8])]) -> Release {
        let path = dir.join("node.tar.gz");
        let gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&path).unwrap(),
            Default::default(),
        );
        let mut builder = tar::Builder::new(gz);
        for (name, content) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            // Written raw: the builder refuses `..` itself.
            let raw = &mut header.as_gnu_mut().unwrap().name;
            raw[..name.len()].copy_from_slice(name.as_bytes());
            header.set_cksum();
            builder.append(&header, *content).unwrap();
        }
        builder
            .into_inner()
            .unwrap()
            .finish()
            .unwrap()
            .flush()
            .unwrap();
        Release {
            version: NODE_VERSION.into(),
            asset_url: format!("file://{}", path.display()),
            size: std::fs::metadata(&path).unwrap().len(),
            sha256: coris_workspace::updates::sha256_file(&path).unwrap(),
        }
    }

    #[test]
    fn the_machines_node_needs_version_20_and_an_npm() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let data = dir.path().join("data");
        script(&bin.join("node"), "echo v18.19.0");
        script(&bin.join("npm"), "exit 0");
        assert_eq!(find(&env(&bin), &data), None, "18 is too old");
        script(&bin.join("node"), "echo v20.11.1");
        let found = find(&env(&bin), &data).unwrap();
        assert_eq!(found.npm, Npm::Program(bin.join("npm")));
        assert_eq!(found.owned, None);
        std::fs::remove_file(bin.join("npm")).unwrap();
        assert_eq!(find(&env(&bin), &data), None, "no npm, no Coris copy");
    }

    #[test]
    fn a_downloaded_node_is_unpacked_and_found_when_the_machine_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let release = tarball(
            dir.path(),
            &[
                ("node-v22.24.0-x/bin/node", b"#!/bin/sh\necho v22.24.0\n"),
                ("node-v22.24.0-x/lib/node_modules/npm/bin/npm-cli.js", b"//"),
            ],
        );
        let done = install(&data, &release).unwrap();
        assert!(done.join("bin/node").is_file());
        assert!(!download_path(&data, &release).exists());
        let found = find(&[], &data).unwrap();
        assert_eq!(found.owned.as_deref(), Some(NODE_VERSION));
        assert_eq!(
            found.npm,
            Npm::Cli(done.join("lib/node_modules/npm/bin/npm-cli.js"))
        );
    }

    #[test]
    fn a_bad_digest_or_an_escaping_entry_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let mut release = tarball(dir.path(), &[("node-v22/bin/node", b"x")]);
        release.sha256 = "0".repeat(64);
        assert!(install(&data, &release).unwrap_err().contains("checksum"));
        assert!(installed(&data).is_none());
        assert!(
            !runtime_dir(&data)
                .join(format!("{NODE_VERSION}.part"))
                .exists()
        );

        let release = tarball(dir.path(), &[("node-v22/../../evil", b"x")]);
        assert!(install(&data, &release).unwrap_err().contains("outside"));
        assert!(!dir.path().join("evil").exists());
        assert!(!data.join("evil").exists());
        assert!(installed(&data).is_none());
    }
}
