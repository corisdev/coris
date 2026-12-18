//! rust-analyzer and taplo: `.gz` release assets on GitHub, checked
//! against a SHA-256 digest before they are unpacked (`019` research R7).

use std::path::{Path, PathBuf};

use crate::defs::Package;
use crate::install::{Record, finish, program_file, staging_dir};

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
pub(crate) fn target() -> Option<(&'static str, &'static str)> {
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

fn not_available(package: Package) -> String {
    format!("{} is not available for this platform", package.name())
}

/// rust-analyzer's release for this machine from GitHub's `latest` answer:
/// the asset's published `sha256:` digest is required.
pub fn rust_analyzer_release(json: &str) -> Result<Release, String> {
    let (arch, os) = target().ok_or_else(|| not_available(Package::RustAnalyzer))?;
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
        .ok_or_else(|| not_available(Package::RustAnalyzer))?;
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

pub(crate) fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// taplo's release for this machine, with Coris's checksum.
pub fn taplo_release() -> Result<Release, String> {
    let (arch, os) = target().ok_or_else(|| not_available(Package::Taplo))?;
    let name = format!("{os}-{arch}");
    let (_, size, sha256) = TAPLO_ASSETS
        .iter()
        .find(|(target, _, _)| *target == name)
        .ok_or_else(|| not_available(Package::Taplo))?;
    Ok(Release {
        version: TAPLO_VERSION.to_owned(),
        asset_url: format!(
            "https://github.com/tamasfe/taplo/releases/download/{TAPLO_VERSION}/taplo-{name}.gz"
        ),
        size: *size,
        sha256: (*sha256).to_owned(),
    })
}

/// The newest release of a GitHub package (a network call for
/// rust-analyzer).
pub fn latest(package: Package) -> Result<Release, String> {
    match package {
        Package::RustAnalyzer => rust_analyzer_release(&coris_workspace::updates::github_json(
            RUST_ANALYZER_LATEST,
        )?),
        Package::Taplo => taplo_release(),
        other => Err(format!("{} is not a GitHub release", other.name())),
    }
}

/// Where the download of `release` goes, for its progress.
pub fn download_path(data_dir: &Path, package: Package, release: &Release) -> PathBuf {
    staging_dir(data_dir, package, &release.version).join(format!("{}.gz", package.name()))
}

/// Bytes received of the download of `release`, and its size.
pub fn download_progress(data_dir: &Path, package: Package, release: &Release) -> (u64, u64) {
    coris_workspace::updates::progress(&download_path(data_dir, package, release), release.size)
}

/// Downloads `release`, checks its checksum, unpacks and marks it runnable,
/// then moves it into place. Only a complete, verified program is ever at
/// the returned path; on any failure nothing of it is left (`019` SC-010).
pub fn install(data_dir: &Path, package: Package, release: &Release) -> Result<PathBuf, String> {
    let staging = staging_dir(data_dir, package, &release.version);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let gz = download_path(data_dir, package, release);
    let name = program_file(package.name());
    let result = fetch_and_unpack(&gz, &staging.join(&name), release);
    let _ = std::fs::remove_file(&gz);
    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let dir = finish(
        &staging,
        &Record {
            package: package.name().into(),
            version: release.version.clone(),
            ..Record::default()
        },
    )?;
    Ok(dir.join(name))
}

fn fetch_and_unpack(gz: &Path, program: &Path, release: &Release) -> Result<(), String> {
    coris_workspace::updates::asset(&release.asset_url, gz, release.size).map_err(|e| e.0)?;
    let sha256 = coris_workspace::updates::sha256_file(gz).map_err(|e| e.to_string())?;
    if sha256 != release.sha256 {
        return Err("the download did not match its checksum".into());
    }
    let unpacked = (|| -> std::io::Result<()> {
        let mut decoder = flate2::read::GzDecoder::new(std::fs::File::open(gz)?);
        let mut out = std::fs::File::create(program)?;
        std::io::copy(&mut decoder, &mut out)?;
        out.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    })();
    unpacked.map_err(|e| format!("could not unpack the download: {e}"))
}

#[cfg(test)]
mod tests {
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
