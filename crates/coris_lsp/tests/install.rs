//! Downloading a server from a fake release on disk (T032, SC-010).

use std::io::Write as _;
use std::path::Path;

use coris_lsp::defs::BuiltIn;
use coris_lsp::install::{Release, check_due, install, installed, mark_checked, remove_older};

/// A `.gz` of `program` at `dir/asset.gz` and its release.
fn fake_release(dir: &Path, version: &str, program: &[u8]) -> Release {
    let path = dir.join(format!("taplo-{version}.gz"));
    let mut encoder =
        flate2::write::GzEncoder::new(std::fs::File::create(&path).unwrap(), Default::default());
    encoder.write_all(program).unwrap();
    encoder.finish().unwrap();
    Release {
        version: version.into(),
        asset_url: format!("file://{}", path.display()),
        size: std::fs::metadata(&path).unwrap().len(),
        sha256: coris_workspace::updates::sha256_file(&path).unwrap(),
    }
}

#[test]
fn a_verified_download_is_unpacked_and_runnable() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let release = fake_release(dir.path(), "0.10.0", b"#!/bin/sh\nexit 0\n");
    let program = install(&data, BuiltIn::Taplo, &release).unwrap();
    assert_eq!(program, data.join("lsp/taplo/0.10.0/taplo"));
    assert_eq!(std::fs::read(&program).unwrap(), b"#!/bin/sh\nexit 0\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111);
    }
    let left: Vec<_> = std::fs::read_dir(program.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["taplo"], "no .gz or .part left");
    assert_eq!(installed(&data, BuiltIn::Taplo).unwrap().1, program);
}

#[test]
fn a_checksum_mismatch_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut release = fake_release(dir.path(), "0.10.0", b"program");
    release.sha256 = "0".repeat(64);
    let error = install(&data, BuiltIn::Taplo, &release).unwrap_err();
    assert!(error.contains("checksum"), "{error}");
    assert!(!data.join("lsp/taplo/0.10.0").exists());
    assert!(installed(&data, BuiltIn::Taplo).is_none());
}

#[test]
fn a_failed_download_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let release = Release {
        version: "0.10.0".into(),
        asset_url: format!("file://{}", dir.path().join("missing.gz").display()),
        size: 10,
        sha256: "0".repeat(64),
    };
    assert!(install(&data, BuiltIn::Taplo, &release).is_err());
    assert!(!data.join("lsp/taplo/0.10.0").exists());
}

#[test]
fn checks_once_a_day_and_old_versions_go() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let now = std::time::SystemTime::now();
    assert!(check_due(&data, BuiltIn::RustAnalyzer, now));
    mark_checked(&data, BuiltIn::RustAnalyzer);
    assert!(!check_due(&data, BuiltIn::RustAnalyzer, now));
    let tomorrow = now + std::time::Duration::from_secs(25 * 60 * 60);
    assert!(check_due(&data, BuiltIn::RustAnalyzer, tomorrow));

    for version in ["2026-12-07", "2026-12-14"] {
        let release = fake_release(dir.path(), version, b"x");
        install(&data, BuiltIn::Taplo, &release).unwrap();
    }
    remove_older(&data, BuiltIn::Taplo, "2026-12-14");
    assert!(!data.join("lsp/taplo/2026-12-07").exists());
    assert!(data.join("lsp/taplo/2026-12-14/taplo").exists());
}
