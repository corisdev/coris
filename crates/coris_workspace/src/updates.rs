//! Updates (`014` R8, `045`): picking a newer release from GitHub's release
//! list, how Coris was installed, the download and its verification. The
//! views only render [`UpdateState`]; nothing here uses GPUI.

mod apply;
mod fetch;
mod install;
mod launcher;
mod offer;
mod verify;

use coris_settings::UpdateChannel;
use serde::Deserialize;

pub use apply::{
    AFTER_UPDATE_ARG, ApplyError, ApplyMode, Pending, STAGING_PREFIX, UpdateResult,
    clean_leftovers, prepare, run_helper, take_result, wait_for_swap,
};
// `asset`, `github_json`, `progress` and `sha256_file` are also used by
// `coris_lsp` to fetch language servers (`019` research R7).
pub use fetch::{
    Downloaded, FetchError, MAX_ASSET_BYTES, RELEASES_URL, ReadyInfo, UpdateDir, asset,
    github_json, part_file, progress, release_list,
};
pub use install::{
    AnnounceReason, InstallKind, InstallProbe, Os, PACKAGE_MARKER, classify, is_source_build,
};
pub(crate) use install::{bundle_of, linux_app_of};
pub use launcher::rename_launcher;
pub use offer::{AssetRef, CheckContext, DISMISS_MS, Offer, UpdateRecord, UpdateState};
pub use verify::{PUBLIC_KEY, Verified, VerifyError, sha256_file, verify};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("the reply could not be read: {0}")]
    Parse(String),
}

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<EntryAsset>,
}

#[derive(Deserialize)]
struct EntryAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    browser_download_url: String,
}

/// The newest release in `json` (GitHub's `GET /repos/{owner}/{repo}/releases`)
/// above `current`, or `None`, with the files `kind` updates from. Drafts are
/// skipped; Stable skips pre-releases unless `current` is one itself (`045`
/// research R13); a tag that is not semver after one leading `v` is skipped.
pub fn newest(
    json: &str,
    current: &str,
    channel: UpdateChannel,
    kind: &InstallKind,
) -> Result<Option<Offer>, UpdateError> {
    let entries: Vec<Entry> =
        serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    let current = parse(current).ok_or_else(|| UpdateError::Parse(format!("version {current}")))?;
    let pre_releases = channel == UpdateChannel::Preview || !current.pre.is_empty();
    let best = entries
        .into_iter()
        .filter(|e| !e.draft && (pre_releases || !e.prerelease))
        .filter_map(|e| Some((parse(&e.tag_name)?, e)))
        .filter(|(version, _)| *version > current)
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(best.map(|(version, entry)| {
        let version = version.to_string();
        let find = |name: Option<String>| {
            let name = name?;
            entry
                .assets
                .iter()
                .find(|a| a.name == name)
                .map(|a| AssetRef {
                    name: a.name.clone(),
                    url: a.browser_download_url.clone(),
                    size: a.size,
                })
        };
        Offer {
            asset: find(kind.asset_name(&version)),
            sums: find(Some("SHA256SUMS.txt".into())),
            signature: find(Some("SHA256SUMS.txt.minisig".into())),
            page_url: entry.html_url,
            version,
        }
    }))
}

/// The channel would offer `version` to a Coris running `current` (a ready
/// pre-release is dropped after a switch to Stable).
pub fn channel_offers(version: &str, current: &str, channel: UpdateChannel) -> bool {
    let (Some(version), Some(current)) = (parse(version), parse(current)) else {
        return false;
    };
    channel == UpdateChannel::Preview || version.pre.is_empty() || !current.pre.is_empty()
}

/// The update kept in `dir` from an earlier run, verified again in full,
/// when it belongs to the running install (`kind`) and is still worth
/// offering (`045` spec Clarifications, FR-013). A kept update that is not
/// newer than `current`, that `channel` would not offer, or that no longer
/// verifies with `key` is deleted; another install's is left alone.
pub fn kept_update(
    dir: &UpdateDir,
    kind: &InstallKind,
    current: &str,
    channel: UpdateChannel,
    key: &str,
) -> Option<ReadyInfo> {
    let (info, files) = dir.read_ready()?;
    if !info.belongs_to(kind) {
        return None;
    }
    let newer = matches!((parse(&info.version), parse(current)), (Some(v), Some(c)) if v > c);
    let trusted = newer
        && channel_offers(&info.version, current, channel)
        && std::fs::read(&files.sums)
            .ok()
            .zip(std::fs::read_to_string(&files.signature).ok())
            .is_some_and(|(sums, signature)| {
                verify(
                    key,
                    &info.version,
                    &sums,
                    &signature,
                    &files.asset_name,
                    &files.asset,
                )
                .is_ok()
            });
    if !trusted {
        dir.remove_ready();
        return None;
    }
    Some(info)
}

fn parse(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn release(tag: &str, draft: bool, pre: bool) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "draft": draft,
            "prerelease": pre,
            "html_url": format!("https://example.test/{tag}"),
            "name": "ignored",
        })
    }

    fn told() -> InstallKind {
        InstallKind::Announce(AnnounceReason::Other)
    }

    fn newest(
        json: &str,
        current: &str,
        channel: UpdateChannel,
    ) -> Result<Option<Offer>, UpdateError> {
        super::newest(json, current, channel, &told())
    }

    fn list(items: &[serde_json::Value]) -> String {
        serde_json::Value::Array(items.to_vec()).to_string()
    }

    #[test]
    fn drafts_are_skipped() {
        let json = list(&[
            release("v2.0.0", true, false),
            release("v1.1.0", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.1.0");
        assert_eq!(found.page_url, "https://example.test/v1.1.0");
    }

    #[test]
    fn stable_skips_pre_releases_and_preview_counts_them() {
        let json = list(&[
            release("v1.2.0-beta.1", false, true),
            release("v1.1.0", false, false),
        ]);
        let stable = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(stable.version, "1.1.0");
        let preview = newest(&json, "1.0.0", UpdateChannel::Preview)
            .unwrap()
            .unwrap();
        assert_eq!(preview.version, "1.2.0-beta.1");
    }

    #[test]
    fn tags_with_and_without_v_are_read() {
        let json = list(&[
            release("1.3.0", false, false),
            release("v1.2.0", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.3.0");
    }

    #[test]
    fn pre_releases_are_ordered() {
        let json = list(&[release("v0.1.0-alpha.2", false, true)]);
        let found = newest(&json, "0.1.0-alpha.1", UpdateChannel::Preview).unwrap();
        assert_eq!(found.unwrap().version, "0.1.0-alpha.2");
        let json = list(&[
            release("v0.1.0-alpha.2", false, true),
            release("v0.1.0", false, false),
        ]);
        let found = newest(&json, "0.1.0-alpha.1", UpdateChannel::Preview).unwrap();
        assert_eq!(found.unwrap().version, "0.1.0");
    }

    #[test]
    fn tags_that_are_not_semver_are_skipped() {
        let json = list(&[
            release("nightly", false, false),
            release("v1.0.1", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.0.1");
    }

    #[test]
    fn nothing_newer_gives_none() {
        let json = list(&[
            release("v1.0.0", false, false),
            release("v0.9.0", false, false),
        ]);
        assert_eq!(newest(&json, "1.0.0", UpdateChannel::Stable).unwrap(), None);
        assert_eq!(newest("[]", "1.0.0", UpdateChannel::Stable).unwrap(), None);
    }

    #[test]
    fn a_reply_that_is_not_a_list_is_an_error() {
        for reply in ["{\"message\": \"Not Found\"}", "<html>", ""] {
            assert!(matches!(
                newest(reply, "1.0.0", UpdateChannel::Stable),
                Err(UpdateError::Parse(_))
            ));
        }
    }

    fn with_assets(tag: &str, pre: bool, names: &[&str]) -> serde_json::Value {
        let mut entry = release(tag, false, pre);
        entry["assets"] = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "size": 7,
                    "browser_download_url": format!("https://example.test/{tag}/{name}"),
                })
            })
            .collect();
        entry
    }

    #[test]
    fn stable_running_a_pre_release_sees_newer_pre_releases() {
        let json = list(&[release("v0.1.0-alpha.7", false, true)]);
        let found = newest(&json, "0.1.0-alpha.6", UpdateChannel::Stable).unwrap();
        assert_eq!(found.unwrap().version, "0.1.0-alpha.7");
        assert!(channel_offers(
            "0.1.0-alpha.7",
            "0.1.0-alpha.6",
            UpdateChannel::Stable
        ));
    }

    #[test]
    fn stable_running_a_release_ignores_pre_releases() {
        let json = list(&[release("v0.2.0-alpha.1", false, true)]);
        assert_eq!(newest(&json, "0.1.0", UpdateChannel::Stable).unwrap(), None);
        assert!(!channel_offers(
            "0.2.0-alpha.1",
            "0.1.0",
            UpdateChannel::Stable
        ));
        assert!(channel_offers(
            "0.2.0-alpha.1",
            "0.1.0",
            UpdateChannel::Preview
        ));
        assert!(channel_offers("0.2.0", "0.1.0", UpdateChannel::Stable));
    }

    #[test]
    fn the_offer_carries_this_installs_asset_and_the_signed_list() {
        let arch = std::env::consts::ARCH;
        let image = InstallKind::LinuxApp {
            folder: PathBuf::from("/a/coris.app"),
        };
        let mine = format!("coris-1.1.0-linux-{arch}.tar.gz");
        let json = list(&[with_assets(
            "v1.1.0",
            false,
            &[
                &mine,
                "coris-1.1.0-macos-aarch64.zip",
                "SHA256SUMS.txt",
                "SHA256SUMS.txt.minisig",
            ],
        )]);
        let offer = super::newest(&json, "1.0.0", UpdateChannel::Stable, &image)
            .unwrap()
            .unwrap();
        assert_eq!(
            offer.asset,
            Some(AssetRef {
                name: mine.clone(),
                url: format!("https://example.test/v1.1.0/{mine}"),
                size: 7,
            })
        );
        assert_eq!(offer.sums.unwrap().name, "SHA256SUMS.txt");
        assert_eq!(offer.signature.unwrap().name, "SHA256SUMS.txt.minisig");
    }

    #[test]
    fn a_release_without_its_signature_or_this_arch_is_announce_only() {
        let image = InstallKind::LinuxApp {
            folder: PathBuf::from("/a/coris.app"),
        };
        let arch = std::env::consts::ARCH;
        let mine = format!("coris-1.1.0-linux-{arch}.tar.gz");
        let unsigned = list(&[with_assets("v1.1.0", false, &[&mine, "SHA256SUMS.txt"])]);
        let offer = super::newest(&unsigned, "1.0.0", UpdateChannel::Stable, &image)
            .unwrap()
            .unwrap();
        assert!(offer.signature.is_none());
        assert!(!offer.installable(&image));
        let other_arch = list(&[with_assets(
            "v1.1.0",
            false,
            &[
                "coris-1.1.0-linux-sparc.tar.gz",
                "SHA256SUMS.txt",
                "SHA256SUMS.txt.minisig",
            ],
        )]);
        let offer = super::newest(&other_arch, "1.0.0", UpdateChannel::Stable, &image)
            .unwrap()
            .unwrap();
        assert!(offer.asset.is_none());
        assert!(!offer.installable(&image));
    }

    /// A ready folder holding the signed 1.1.0 fixture, kept by `kind`.
    fn kept(dir: &std::path::Path, kind: &InstallKind, version: &str) -> UpdateDir {
        let fixtures =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/updates");
        let update = UpdateDir::new(dir);
        let ready = update.ready();
        std::fs::create_dir_all(&ready).unwrap();
        let asset = "coris-1.1.0-linux-x86_64.tar.gz";
        std::fs::copy(fixtures.join(asset), ready.join(asset)).unwrap();
        std::fs::copy(
            fixtures.join("SHA256SUMS-1.1.0.txt"),
            ready.join("SHA256SUMS.txt"),
        )
        .unwrap();
        std::fs::copy(
            fixtures.join("SHA256SUMS-1.1.0.txt.minisig"),
            ready.join("SHA256SUMS.txt.minisig"),
        )
        .unwrap();
        let info = ReadyInfo {
            version: version.into(),
            asset: asset.into(),
            sha256: String::new(),
            kind: kind.name().unwrap().into(),
            target: kind.target().unwrap().to_path_buf(),
            page_url: String::new(),
        };
        std::fs::write(ready.join("ready.json"), serde_json::to_vec(&info).unwrap()).unwrap();
        update
    }

    fn test_key() -> String {
        std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/updates/test.pub"),
        )
        .unwrap()
    }

    fn image(path: &str) -> InstallKind {
        InstallKind::LinuxApp {
            folder: PathBuf::from(path),
        }
    }

    #[test]
    fn a_kept_update_is_offered_again_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let kind = image("/a/coris.app");
        let update = kept(dir.path(), &kind, "1.1.0");
        let info =
            kept_update(&update, &kind, "1.0.0", UpdateChannel::Stable, &test_key()).unwrap();
        assert_eq!(info.version, "1.1.0");
        assert!(update.read_ready().is_some());
    }

    #[test]
    fn a_kept_update_that_no_longer_verifies_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let kind = image("/a/coris.app");
        let update = kept(dir.path(), &kind, "1.1.0");
        std::fs::write(
            update.ready().join("coris-1.1.0-linux-x86_64.tar.gz"),
            b"changed",
        )
        .unwrap();
        assert_eq!(
            kept_update(&update, &kind, "1.0.0", UpdateChannel::Stable, &test_key()),
            None
        );
        assert!(!update.ready().exists());
        // Signed by a key this build does not hold.
        let update = kept(dir.path(), &kind, "1.1.0");
        assert_eq!(
            kept_update(&update, &kind, "1.0.0", UpdateChannel::Stable, "UNSET"),
            None
        );
        assert!(!update.ready().exists());
    }

    #[test]
    fn a_kept_update_that_is_not_newer_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let kind = image("/a/coris.app");
        let update = kept(dir.path(), &kind, "1.1.0");
        assert_eq!(
            kept_update(&update, &kind, "1.1.0", UpdateChannel::Stable, &test_key()),
            None
        );
        assert!(!update.ready().exists());
    }

    #[test]
    fn another_installs_ready_update_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let owner = image("/a/coris.app");
        let update = kept(dir.path(), &owner, "1.1.0");
        for other in [
            image("/b/coris.app"),
            InstallKind::MacApp {
                bundle: PathBuf::from("/a/coris.app"),
            },
            InstallKind::Announce(AnnounceReason::PackageManaged),
        ] {
            assert_eq!(
                kept_update(&update, &other, "1.0.0", UpdateChannel::Stable, &test_key()),
                None
            );
            assert!(update.read_ready().is_some());
        }
    }

    #[test]
    fn switching_to_stable_deletes_a_ready_pre_release() {
        let dir = tempfile::tempdir().unwrap();
        let kind = image("/a/coris.app");
        // The ready.json says a pre-release; Stable on a release drops it
        // before the signature is even read.
        let update = kept(dir.path(), &kind, "1.1.0-beta.1");
        assert_eq!(
            kept_update(&update, &kind, "1.0.0", UpdateChannel::Stable, &test_key()),
            None
        );
        assert!(!update.ready().exists());
    }

    #[test]
    fn a_newer_download_replaces_the_kept_one() {
        let dir = tempfile::tempdir().unwrap();
        let kind = image("/a/coris.app");
        let update = kept(dir.path(), &kind, "1.1.0");
        let staged = dir.path().join("staged");
        std::fs::create_dir_all(&staged).unwrap();
        let files = Downloaded {
            asset: staged.join("coris-1.2.0-linux-x86_64.tar.gz"),
            asset_name: "coris-1.2.0-linux-x86_64.tar.gz".into(),
            sums: staged.join("SHA256SUMS.txt"),
            signature: staged.join("SHA256SUMS.txt.minisig"),
        };
        for path in [&files.asset, &files.sums, &files.signature] {
            std::fs::write(path, b"x").unwrap();
        }
        let (mut info, _) = update.read_ready().unwrap();
        info.version = "1.2.0".into();
        info.asset = files.asset_name.clone();
        update.make_ready(&files, &info).unwrap();
        let (read, kept) = update.read_ready().unwrap();
        assert_eq!(read.version, "1.2.0");
        assert!(kept.asset.exists());
        assert!(
            !update
                .ready()
                .join("coris-1.1.0-linux-x86_64.tar.gz")
                .exists()
        );
    }
}
