//! Finding a built-in server's program (research R7, FR-021): the path set
//! in settings, else one on the login `PATH` that answers `--version`, else
//! the newest copy Coris downloaded; and downloading one, verified, when
//! none is found (US7).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::defs::BuiltIn;

/// How long `<program> --version` may take before the program is passed
/// over (a rustup proxy without its component can hang on a prompt).
const VERSION_CHECK: Duration = Duration::from_secs(5);

/// `<data>/lsp`, where downloaded servers live.
pub fn lsp_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("lsp")
}

fn program_name(kind: BuiltIn) -> String {
    if cfg!(windows) {
        format!("{}.exe", kind.name())
    } else {
        kind.name().to_owned()
    }
}

/// `PATH` as the environment the servers get holds it.
fn path_var(env: &[(OsString, OsString)]) -> Option<&OsString> {
    env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v)
}

/// The first file called `name` on `env`'s `PATH`.
pub fn find_on_path(name: &str, env: &[(OsString, OsString)]) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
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

/// The newest verified copy under `<data>/lsp/<server>/<version>/`.
pub fn installed(data_dir: &Path, kind: BuiltIn) -> Option<(String, PathBuf)> {
    let dir = lsp_dir(data_dir).join(kind.name());
    let mut versions: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| {
            let version = e.file_name().to_string_lossy().into_owned();
            (version, e.path().join(program_name(kind)))
        })
        .filter(|(_, program)| program.is_file())
        .collect();
    versions.sort_by(|a, b| compare_versions(&a.0, &b.0));
    versions.pop()
}

/// Orders `2026-12-14` dates and `0.10.0` versions alike: numbers as
/// numbers, part by part.
fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parts(a).cmp(&parts(b)).then_with(|| a.cmp(b))
}

/// Where a built-in server's program comes from, without downloading.
pub fn locate(
    kind: BuiltIn,
    path_setting: Option<&str>,
    env: &[(OsString, OsString)],
    data_dir: &Path,
) -> Result<PathBuf, String> {
    if let Some(path) = path_setting {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!(
                "{} was not found at {}",
                kind.name(),
                path.display()
            ))
        };
    }
    if let Some(found) = find_on_path(kind.name(), env)
        && answers_version(&found, env)
    {
        return Ok(found);
    }
    installed(data_dir, kind)
        .map(|(_, p)| p)
        .ok_or_else(|| format!("{} is not installed", kind.name()))
}

/// A program to download (data-model.md `Release`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub asset_url: String,
    pub size: u64,
    /// Lower-case hex SHA-256 of the asset.
    pub sha256: String,
}

/// The release list of rust-analyzer: its newest release.
pub const RUST_ANALYZER_LATEST: &str =
    "https://api.github.com/repos/rust-lang/rust-analyzer/releases/latest";

/// taplo publishes no checksums: Coris ships them, per target.
const TAPLO_VERSION: &str = "0.10.0";
const TAPLO_ASSETS: [(&str, u64, &str); 4] = [
    (
        "darwin-aarch64",
        4_616_415,
        "713734314c3e71894b9e77513c5349835eefbd52908445a0d73b0c7dc469347d",
    ),
    (
        "darwin-x86_64",
        4_921_954,
        "898122cde3a0b1cd1cbc2d52d3624f23338218c91b5ddb71518236a4c2c10ef2",
    ),
    (
        "linux-aarch64",
        4_631_779,
        "033681d01eec8376c3fd38fa3703c79316f5e14bb013d859943b60a07bccdcc3",
    ),
    (
        "linux-x86_64",
        5_116_068,
        "8fe196b894ccf9072f98d4e1013a180306e17d244830b03986ee5e8eabeb6156",
    ),
];

/// This machine's `(arch, os)`, when Coris can download servers for it.
fn target() -> Option<(&'static str, &'static str)> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86_64" => "x86_64",
        _ => return None,
    };
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        "linux" => "linux",
        _ => return None,
    };
    Some((arch, os))
}

fn not_available(kind: BuiltIn) -> String {
    format!("{} is not available for this platform", kind.name())
}

/// rust-analyzer's release for this machine from GitHub's `latest` answer:
/// the asset's published `sha256:` digest is required.
pub fn rust_analyzer_release(json: &str) -> Result<Release, String> {
    let (arch, os) = target().ok_or_else(|| not_available(BuiltIn::RustAnalyzer))?;
    let triple = if os == "darwin" {
        "apple-darwin"
    } else {
        "unknown-linux-gnu"
    };
    rust_analyzer_release_for(json, &format!("rust-analyzer-{arch}-{triple}.gz"))
}

fn rust_analyzer_release_for(json: &str, asset: &str) -> Result<Release, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let version = value["tag_name"]
        .as_str()
        .ok_or("the release has no version")?
        .to_owned();
    let found = value["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"] == asset))
        .ok_or_else(|| not_available(BuiltIn::RustAnalyzer))?;
    let sha256 = found["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| is_sha256(d))
        .ok_or("rust-analyzer's release has no checksum")?
        .to_owned();
    Ok(Release {
        version,
        asset_url: found["browser_download_url"]
            .as_str()
            .ok_or("the release has no download")?
            .to_owned(),
        size: found["size"].as_u64().unwrap_or(0),
        sha256,
    })
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// taplo's release for this machine, with Coris's checksum.
pub fn taplo_release() -> Result<Release, String> {
    let (arch, os) = target().ok_or_else(|| not_available(BuiltIn::Taplo))?;
    let name = format!("{os}-{arch}");
    let (_, size, sha256) = TAPLO_ASSETS
        .iter()
        .find(|(target, _, _)| *target == name)
        .ok_or_else(|| not_available(BuiltIn::Taplo))?;
    Ok(Release {
        version: TAPLO_VERSION.to_owned(),
        asset_url: format!(
            "https://github.com/tamasfe/taplo/releases/download/{TAPLO_VERSION}/taplo-{name}.gz"
        ),
        size: *size,
        sha256: (*sha256).to_owned(),
    })
}

/// The newest release of `kind` (a network call for rust-analyzer).
pub fn latest(kind: BuiltIn) -> Result<Release, String> {
    match kind {
        BuiltIn::RustAnalyzer => rust_analyzer_release(&coris_workspace::updates::github_json(
            RUST_ANALYZER_LATEST,
        )?),
        BuiltIn::Taplo => taplo_release(),
    }
}

/// Where the download of `release` goes, for its progress.
pub fn download_path(data_dir: &Path, kind: BuiltIn, release: &Release) -> PathBuf {
    lsp_dir(data_dir)
        .join(kind.name())
        .join(&release.version)
        .join(format!("{}.gz", kind.name()))
}

/// Bytes received of the download of `release`, and its size.
pub fn download_progress(data_dir: &Path, kind: BuiltIn, release: &Release) -> (u64, u64) {
    coris_workspace::updates::progress(&download_path(data_dir, kind, release), release.size)
}

/// Downloads `release`, checks its checksum, unpacks and marks it runnable.
/// Only a complete, verified program is ever at the returned path; on any
/// failure nothing of it is left (SC-010).
pub fn install(data_dir: &Path, kind: BuiltIn, release: &Release) -> Result<PathBuf, String> {
    let gz = download_path(data_dir, kind, release);
    let dir = gz
        .parent()
        .expect("the download has a folder")
        .to_path_buf();
    let program = dir.join(program_name(kind));
    let result = fetch_and_unpack(&gz, &program, release);
    let _ = std::fs::remove_file(&gz);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result.map(|()| program)
}

fn fetch_and_unpack(gz: &Path, program: &Path, release: &Release) -> Result<(), String> {
    coris_workspace::updates::asset(&release.asset_url, gz, release.size).map_err(|e| e.0)?;
    let sha256 = coris_workspace::updates::sha256_file(gz).map_err(|e| e.to_string())?;
    if sha256 != release.sha256 {
        return Err("the download did not match its checksum".into());
    }
    let mut part = program.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let unpacked = (|| -> std::io::Result<()> {
        let mut decoder = flate2::read::GzDecoder::new(std::fs::File::open(gz)?);
        let mut out = std::fs::File::create(&part)?;
        std::io::copy(&mut decoder, &mut out)?;
        out.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755))?;
        }
        std::fs::rename(&part, program)
    })();
    if let Err(e) = unpacked {
        let _ = std::fs::remove_file(&part);
        return Err(format!("could not unpack the download: {e}"));
    }
    Ok(())
}

/// Whether a day passed since the last update check of `kind`.
pub fn check_due(data_dir: &Path, kind: BuiltIn, now: std::time::SystemTime) -> bool {
    let file = lsp_dir(data_dir).join(kind.name()).join("checked");
    std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        // Checked "after" now (clocks differ by a little): not due.
        .map(|at| now.duration_since(at).unwrap_or_default())
        .is_none_or(|age| age >= Duration::from_secs(24 * 60 * 60))
}

/// Records an update check of `kind` now.
pub fn mark_checked(data_dir: &Path, kind: BuiltIn) {
    let dir = lsp_dir(data_dir).join(kind.name());
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("checked"), "");
    }
}

/// Removes the downloaded versions of `kind` older than `kept` (after the
/// newer one started once, US7 s4).
pub fn remove_older(data_dir: &Path, kind: BuiltIn, kept: &str) {
    let dir = lsp_dir(data_dir).join(kind.name());
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_dir()) && compare_versions(&name, kept).is_lt() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The version of a downloaded program path (`<data>/lsp/<server>/<version>/<program>`).
pub fn version_of(data_dir: &Path, program: &Path) -> Option<String> {
    let rest = program.strip_prefix(lsp_dir(data_dir)).ok()?;
    let mut parts = rest.components();
    parts.next()?;
    Some(parts.next()?.as_os_str().to_string_lossy().into_owned())
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn taplo_checksums_are_sha256_for_every_target() {
        for (target, size, sha256) in TAPLO_ASSETS {
            assert!(is_sha256(sha256), "{target}");
            assert!(size > 0);
        }
        if target().is_some() {
            let release = taplo_release().unwrap();
            assert_eq!(release.version, "0.10.0");
            assert!(release.asset_url.ends_with(".gz"));
        }
    }

    #[test]
    fn rust_analyzer_needs_its_asset_and_a_digest() {
        let json = |digest: &str| {
            serde_json::json!({
                "tag_name": "2026-12-14",
                "assets": [{
                    "name": "rust-analyzer-x86_64-unknown-linux-gnu.gz",
                    "size": 10,
                    "digest": digest,
                    "browser_download_url": "https://example.invalid/ra.gz"
                }]
            })
            .to_string()
        };
        let asset = "rust-analyzer-x86_64-unknown-linux-gnu.gz";
        let sha = "a".repeat(64);
        let release = rust_analyzer_release_for(&json(&format!("sha256:{sha}")), asset).unwrap();
        assert_eq!(release.version, "2026-12-14");
        assert_eq!(release.sha256, sha);
        assert_eq!(release.size, 10);
        assert!(rust_analyzer_release_for(&json(""), asset).is_err());
        assert!(
            rust_analyzer_release_for(&json(&format!("sha256:{sha}")), "other.gz")
                .unwrap_err()
                .contains("not available")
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
    fn the_setting_wins_then_path_then_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let data = dir.path().join("data");
        std::fs::create_dir_all(&bin).unwrap();
        let env = env_with_path(&bin);

        assert_eq!(
            locate(BuiltIn::Taplo, None, &env, &data).unwrap_err(),
            "taplo is not installed"
        );

        let v1 = data.join("lsp/taplo/0.9.0");
        let v2 = data.join("lsp/taplo/0.10.0");
        std::fs::create_dir_all(&v1).unwrap();
        std::fs::create_dir_all(&v2).unwrap();
        script(&v1.join("taplo"), "exit 0");
        script(&v2.join("taplo"), "exit 0");
        // A partial download is never picked.
        std::fs::create_dir_all(data.join("lsp/taplo/0.11.0")).unwrap();
        std::fs::write(data.join("lsp/taplo/0.11.0/taplo.part"), "").unwrap();
        assert_eq!(
            locate(BuiltIn::Taplo, None, &env, &data).unwrap(),
            v2.join("taplo")
        );

        script(&bin.join("taplo"), "exit 0");
        assert_eq!(
            locate(BuiltIn::Taplo, None, &env, &data).unwrap(),
            bin.join("taplo")
        );

        let own = dir.path().join("own-taplo");
        script(&own, "exit 0");
        assert_eq!(
            locate(BuiltIn::Taplo, Some(own.to_str().unwrap()), &env, &data).unwrap(),
            own
        );
        assert!(locate(BuiltIn::Taplo, Some("/no/such"), &env, &data).is_err());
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
        assert!(locate(BuiltIn::RustAnalyzer, None, &env, &dir.path().join("d")).is_err());
    }

    #[test]
    fn versions_order_numerically() {
        assert!(compare_versions("0.10.0", "0.9.0").is_gt());
        assert!(compare_versions("2026-12-14", "2026-12-07").is_gt());
    }
}
