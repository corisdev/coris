//! Trusting a download (`045` FR-005, contracts/release-assets.md): the
//! minisign (ed25519) signature of `SHA256SUMS.txt` with the built-in key,
//! its signed comment `coris v<version>`, the asset's line, the asset's hash.

use std::io::Read as _;
use std::path::Path;

use minisign_verify::{PublicKey, Signature};
use sha2::{Digest as _, Sha256};

/// The release signing key built into the app. Until the maintainer adds the
/// real one it holds `UNSET`, and nothing verifies.
pub const PUBLIC_KEY: &str = include_str!("../../../../assets/update/coris.pub");

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("this build has no update signing key")]
    KeyNotConfigured,
    #[error("the update signing key cannot be read")]
    BadKey,
    #[error("the signature of the checksums does not verify")]
    Signature,
    #[error("the checksums are signed for {found:?}, not {expected:?}")]
    Comment { expected: String, found: String },
    #[error("the checksums do not list {0}")]
    NotListed(String),
    #[error("{0} does not match its checksum")]
    Hash(String),
    #[error("{0}")]
    Io(String),
}

impl VerifyError {
    /// Worth trying again at the next check: the file may simply have been
    /// cut off or changed on the way. The others mean the release itself is
    /// not trustworthy.
    pub fn retry(&self) -> bool {
        matches!(self, Self::Hash(_) | Self::Io(_))
    }
}

/// What passed: the asset's SHA-256, for `ready.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub sha256: String,
}

/// Verifies `asset` (a file named `asset_name` in the release of `version`)
/// against `sums` (the bytes of `SHA256SUMS.txt`) and `signature` (the text
/// of its `.minisig`), with `key` (a minisign public key file's text).
pub fn verify(
    key: &str,
    version: &str,
    sums: &[u8],
    signature: &str,
    asset_name: &str,
    asset: &Path,
) -> Result<Verified, VerifyError> {
    let key = key.trim();
    if key.is_empty() || key == "UNSET" {
        return Err(VerifyError::KeyNotConfigured);
    }
    let key = PublicKey::decode(key)
        .or_else(|_| PublicKey::from_base64(key))
        .map_err(|_| VerifyError::BadKey)?;
    let signature = Signature::decode(signature).map_err(|_| VerifyError::Signature)?;
    key.verify(sums, &signature, false)
        .map_err(|_| VerifyError::Signature)?;
    let expected = format!("coris v{version}");
    if signature.trusted_comment() != expected {
        return Err(VerifyError::Comment {
            expected,
            found: signature.trusted_comment().to_owned(),
        });
    }
    let listed = listed_hash(sums, asset_name)
        .ok_or_else(|| VerifyError::NotListed(asset_name.to_owned()))?;
    let sha256 = sha256_file(asset).map_err(|e| VerifyError::Io(e.to_string()))?;
    if !listed.eq_ignore_ascii_case(&sha256) {
        return Err(VerifyError::Hash(asset_name.to_owned()));
    }
    Ok(Verified { sha256 })
}

/// The hash `sums` gives for `name` (lines `<hex>  <name>`, or
/// `<hex> *<name>` for binary mode).
fn listed_hash(sums: &[u8], name: &str) -> Option<String> {
    let text = std::str::from_utf8(sums).ok()?;
    text.lines().find_map(|line| {
        let (hash, rest) = line.split_once(' ')?;
        let file = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('*'))?;
        (file == name && hash.len() == 64).then(|| hash.to_owned())
    })
}

/// The SHA-256 of a file, in lower-case hex.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const ASSET: &str = "coris-1.1.0-linux-x86_64.AppImage";

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/updates")
            .join(name)
    }

    fn read(name: &str) -> String {
        std::fs::read_to_string(fixture(name)).unwrap()
    }

    fn check(sums: &str, signature: &str, asset: &Path) -> Result<Verified, VerifyError> {
        verify(
            &read("test.pub"),
            "1.1.0",
            sums.as_bytes(),
            signature,
            ASSET,
            asset,
        )
    }

    #[test]
    fn a_signed_listed_asset_verifies() {
        let verified = check(
            &read("SHA256SUMS-1.1.0.txt"),
            &read("SHA256SUMS-1.1.0.txt.minisig"),
            &fixture(ASSET),
        )
        .unwrap();
        assert_eq!(verified.sha256, sha256_file(&fixture(ASSET)).unwrap());
        assert_eq!(verified.sha256.len(), 64);
    }

    #[test]
    fn a_signature_by_another_key_fails() {
        let err = check(
            &read("SHA256SUMS-1.1.0.txt"),
            &read("SHA256SUMS-1.1.0.wrong-key.minisig"),
            &fixture(ASSET),
        )
        .unwrap_err();
        assert_eq!(err, VerifyError::Signature);
        assert!(!err.retry());
    }

    #[test]
    fn a_tampered_list_fails() {
        let sums = read("SHA256SUMS-1.1.0.txt").replacen('3', "4", 1);
        let err = check(
            &sums,
            &read("SHA256SUMS-1.1.0.txt.minisig"),
            &fixture(ASSET),
        )
        .unwrap_err();
        assert_eq!(err, VerifyError::Signature);
    }

    #[test]
    fn a_tampered_asset_fails_and_is_worth_a_retry() {
        let dir = tempfile::tempdir().unwrap();
        let asset = dir.path().join(ASSET);
        std::fs::write(&asset, b"coris 1.1.0 test asset, changed\n").unwrap();
        let err = check(
            &read("SHA256SUMS-1.1.0.txt"),
            &read("SHA256SUMS-1.1.0.txt.minisig"),
            &asset,
        )
        .unwrap_err();
        assert_eq!(err, VerifyError::Hash(ASSET.into()));
        assert!(err.retry());
    }

    #[test]
    fn an_asset_the_list_does_not_name_fails() {
        let err = verify(
            &read("test.pub"),
            "1.1.0",
            read("SHA256SUMS-1.1.0.txt").as_bytes(),
            &read("SHA256SUMS-1.1.0.txt.minisig"),
            "coris-1.1.0-linux-riscv64.AppImage",
            &fixture(ASSET),
        )
        .unwrap_err();
        assert_eq!(
            err,
            VerifyError::NotListed("coris-1.1.0-linux-riscv64.AppImage".into())
        );
        assert!(!err.retry());
    }

    #[test]
    fn the_list_of_an_older_version_cannot_be_replayed() {
        let err = check(
            &read("SHA256SUMS-1.0.0.txt"),
            &read("SHA256SUMS-1.0.0.txt.minisig"),
            &fixture(ASSET),
        )
        .unwrap_err();
        assert_eq!(
            err,
            VerifyError::Comment {
                expected: "coris v1.1.0".into(),
                found: "coris v1.0.0".into()
            }
        );
    }

    #[test]
    fn a_missing_or_garbled_signature_fails() {
        for signature in ["", "untrusted comment: x\nnot base64\n"] {
            assert_eq!(
                check(&read("SHA256SUMS-1.1.0.txt"), signature, &fixture(ASSET)).unwrap_err(),
                VerifyError::Signature
            );
        }
    }

    #[test]
    fn the_placeholder_key_verifies_nothing() {
        for key in ["UNSET\n", ""] {
            let err = verify(
                key,
                "1.1.0",
                read("SHA256SUMS-1.1.0.txt").as_bytes(),
                &read("SHA256SUMS-1.1.0.txt.minisig"),
                ASSET,
                &fixture(ASSET),
            )
            .unwrap_err();
            assert_eq!(err, VerifyError::KeyNotConfigured);
        }
        // The built-in key is the placeholder until the maintainer adds one,
        // and never the test key.
        assert_ne!(PUBLIC_KEY.trim(), read("test.pub").trim());
    }

    #[test]
    fn a_missing_asset_is_an_io_error() {
        let err = check(
            &read("SHA256SUMS-1.1.0.txt"),
            &read("SHA256SUMS-1.1.0.txt.minisig"),
            Path::new("/nowhere/coris.AppImage"),
        )
        .unwrap_err();
        assert!(matches!(err, VerifyError::Io(_)));
    }
}
