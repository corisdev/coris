//! The network side of updates, through the `curl` CLI only (`045` FR-004,
//! research R3): the release list, and a release's files into
//! `<data>/update/`. Nothing but the request is sent: no header carries a
//! token or a cookie (FR-011).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::{InstallKind, Offer};

/// The release list the check reads (`014` R8).
pub const RELEASES_URL: &str = "https://api.github.com/repos/corisdev/coris/releases?per_page=30";

/// The same list once the organization is renamed: GitHub answers 404 to API
/// requests that use an organization's old name.
const RENAMED_RELEASES_URL: &str =
    "https://api.github.com/repos/shoaldev/coris/releases?per_page=30";

/// No release file above this size is fetched (spec Edge Cases).
pub const MAX_ASSET_BYTES: u64 = 1 << 30;

/// A download, or a part of one, cannot finish.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct FetchError(pub String);

/// `curl` for the release list.
pub fn release_list() -> Result<String, String> {
    json_or_renamed(RELEASES_URL, RENAMED_RELEASES_URL)
}

/// The document at `url`, or at `renamed` when `url` answers 404. Any other
/// failure (offline, rate limit) is returned as it is.
fn json_or_renamed(url: &str, renamed: &str) -> Result<String, String> {
    match github_json(url) {
        Err(e) if e.contains("error: 404") => github_json(renamed),
        result => result,
    }
}

/// `curl` for one GitHub API document (the release list here, a language
/// server's latest release in `coris_lsp`), in 10 s at most.
pub fn github_json(url: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "10",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .map_err(|e| curl_missing(&e))?;
    if output.status.success() {
        return String::from_utf8(output.stdout).map_err(|e| e.to_string());
    }
    Err(curl_error(&output.stderr))
}

fn curl_missing(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "curl was not found".to_owned(),
        _ => e.to_string(),
    }
}

fn curl_error(stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr);
    let line = stderr.lines().last().unwrap_or("no reply").trim();
    line.strip_prefix("curl: ").unwrap_or(line).to_owned()
}

/// The arguments that fetch `url` into `part`.
fn asset_args(url: &str, part: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-fsSL",
        "--max-time",
        "1800",
        "--max-filesize",
        &MAX_ASSET_BYTES.to_string(),
        "-o",
    ]
    .iter()
    .map(OsString::from)
    .collect();
    args.push(part.into());
    args.push(url.into());
    args
}

/// Fetches `url` to `dest` through `<dest>.part`, renamed when complete. A
/// failed or refused download leaves neither file.
pub fn asset(url: &str, dest: &Path, size: u64) -> Result<(), FetchError> {
    if size > MAX_ASSET_BYTES {
        return Err(FetchError(format!(
            "{} is larger than 1 GiB",
            dest.file_name().unwrap_or_default().to_string_lossy()
        )));
    }
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| FetchError(format!("{}: {e}", dir.display())))?;
    }
    let part = part_file(dest);
    let output = Command::new("curl")
        .args(asset_args(url, &part))
        .output()
        .map_err(|e| FetchError(curl_missing(&e)));
    let result = match output {
        Ok(output) if output.status.success() => {
            std::fs::rename(&part, dest).map_err(|e| FetchError(e.to_string()))
        }
        Ok(output) => Err(FetchError(curl_error(&output.stderr))),
        Err(e) => Err(e),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// `<dest>.part`, the file a download writes to.
pub fn part_file(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Bytes received so far of a download to `dest`, and the expected total.
pub fn progress(dest: &Path, total: u64) -> (u64, u64) {
    let received = std::fs::metadata(part_file(dest)).map_or(0, |m| m.len());
    (received.min(total), total)
}

/// What `ready.json` records about a verified update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyInfo {
    pub version: String,
    pub asset: String,
    pub sha256: String,
    /// `mac-app` or `linux-app`, of the install that downloaded it.
    pub kind: String,
    /// The path that install replaces.
    pub target: PathBuf,
    /// The release page, for "Release notes" after a restart.
    #[serde(default)]
    pub page_url: String,
}

impl ReadyInfo {
    /// The update belongs to the running install (`045` FR-013).
    pub fn belongs_to(&self, kind: &InstallKind) -> bool {
        kind.name() == Some(self.kind.as_str()) && kind.target() == Some(self.target.as_path())
    }
}

/// `<data>/update/` and what lives in it (data-model.md, Folders).
#[derive(Debug, Clone)]
pub struct UpdateDir {
    pub root: PathBuf,
}

const SUMS: &str = "SHA256SUMS.txt";
const SIGNATURE: &str = "SHA256SUMS.txt.minisig";

impl UpdateDir {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join("update"),
        }
    }

    /// Where downloads go before they are verified.
    pub fn downloads(&self) -> PathBuf {
        self.root.join("download")
    }

    pub fn ready(&self) -> PathBuf {
        self.root.join("ready")
    }

    /// Fetches the offer's asset, list and signature into a fresh download
    /// folder; `None` fields make the offer announce-only and are refused.
    pub fn download(&self, offer: &Offer) -> Result<Downloaded, FetchError> {
        let (Some(asset), Some(sums), Some(signature)) =
            (&offer.asset, &offer.sums, &offer.signature)
        else {
            return Err(FetchError("the release has no signed checksums".into()));
        };
        let dir = self.downloads();
        let _ = std::fs::remove_dir_all(&dir);
        let files = Downloaded {
            asset: dir.join(&asset.name),
            asset_name: asset.name.clone(),
            sums: dir.join(SUMS),
            signature: dir.join(SIGNATURE),
        };
        let result = self::asset(&sums.url, &files.sums, sums.size)
            .and_then(|()| self::asset(&signature.url, &files.signature, signature.size))
            .and_then(|()| self::asset(&asset.url, &files.asset, asset.size));
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        result.map(|()| files)
    }

    /// Moves a verified download into the ready folder with its
    /// `ready.json`, replacing the one kept before.
    pub fn make_ready(&self, files: &Downloaded, info: &ReadyInfo) -> Result<(), FetchError> {
        let io = |e: std::io::Error| FetchError(e.to_string());
        let ready = self.ready();
        let _ = std::fs::remove_dir_all(&ready);
        std::fs::create_dir_all(&ready).map_err(io)?;
        let result = (|| {
            std::fs::rename(&files.asset, ready.join(&files.asset_name))?;
            std::fs::rename(&files.sums, ready.join(SUMS))?;
            std::fs::rename(&files.signature, ready.join(SIGNATURE))?;
            let json = serde_json::to_vec_pretty(info).map_err(std::io::Error::other)?;
            std::fs::write(ready.join("ready.json"), json)
        })()
        .map_err(io);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&ready);
        }
        let _ = std::fs::remove_dir_all(self.downloads());
        result
    }

    /// The kept update and its files, if `ready.json` reads.
    pub fn read_ready(&self) -> Option<(ReadyInfo, Downloaded)> {
        let ready = self.ready();
        let info: ReadyInfo =
            serde_json::from_slice(&std::fs::read(ready.join("ready.json")).ok()?).ok()?;
        let files = Downloaded {
            asset: ready.join(&info.asset),
            asset_name: info.asset.clone(),
            sums: ready.join(SUMS),
            signature: ready.join(SIGNATURE),
        };
        Some((info, files))
    }

    pub fn remove_ready(&self) {
        let _ = std::fs::remove_dir_all(self.ready());
    }

    pub fn remove_downloads(&self) {
        let _ = std::fs::remove_dir_all(self.downloads());
    }
}

/// The three files of an update, downloaded or kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    pub asset: PathBuf,
    pub asset_name: String,
    pub sums: PathBuf,
    pub signature: PathBuf,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::AssetRef;

    fn url(path: &Path) -> String {
        format!("file://{}", path.display())
    }

    fn served(dir: &Path, name: &str, body: &[u8]) -> AssetRef {
        let path = dir.join("served").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        AssetRef {
            name: name.into(),
            url: url(&path),
            size: body.len() as u64,
        }
    }

    /// Answers one request per entry of `replies` (status line, body), then
    /// returns the paths that were asked for.
    fn serve(
        replies: Vec<(&'static str, &'static str)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let mut paths = Vec::new();
            for (status, body) in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                paths.push(request.split(' ').nth(1).unwrap().to_owned());
                while !lines.next().unwrap().unwrap().is_empty() {}
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
            paths
        });
        (base, served)
    }

    #[test]
    fn a_renamed_organization_still_gives_the_release_list() {
        let (base, served) = serve(vec![("404 Not Found", "{}"), ("200 OK", "[]")]);
        let list = json_or_renamed(&format!("{base}/old"), &format!("{base}/new"));
        assert_eq!(list.as_deref(), Ok("[]"));
        assert_eq!(served.join().unwrap(), ["/old", "/new"]);
    }

    #[test]
    fn only_a_404_asks_for_the_renamed_list() {
        for reply in [("200 OK", "[]"), ("403 Forbidden", "{}")] {
            let (base, served) = serve(vec![reply]);
            // The server is gone after one reply, so a second request would
            // fail with a connection error.
            let list = json_or_renamed(&format!("{base}/old"), &format!("{base}/new"));
            assert_eq!(served.join().unwrap(), ["/old"]);
            match list {
                Ok(body) => assert_eq!(body, "[]"),
                Err(e) => assert!(e.ends_with("error: 403"), "{e}"),
            }
        }
    }

    #[test]
    fn an_asset_arrives_whole_under_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let source = served(dir.path(), "a.bin", b"payload");
        let dest = dir.path().join("out/a.bin");
        asset(&source.url, &dest, source.size).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"payload");
        assert!(!part_file(&dest).exists());
    }

    #[test]
    fn a_missing_file_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.bin");
        let err = asset(&url(&dir.path().join("missing")), &dest, 10).unwrap_err();
        assert!(!err.0.is_empty());
        assert!(!dest.exists() && !part_file(&dest).exists());
    }

    #[test]
    fn a_file_over_the_cap_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let source = served(dir.path(), "a.bin", b"payload");
        let dest = dir.path().join("a.bin");
        assert!(asset(&source.url, &dest, MAX_ASSET_BYTES + 1).is_err());
        assert!(!dest.exists() && !part_file(&dest).exists());
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let source = served(dir.path(), "a.bin", b"payload");
        let blocker = dir.path().join("file");
        std::fs::write(&blocker, b"").unwrap();
        assert!(asset(&source.url, &blocker.join("a.bin"), source.size).is_err());
    }

    #[test]
    fn the_arguments_carry_no_credentials() {
        let args = asset_args("https://example.test/a", Path::new("/tmp/a.part"));
        let text: Vec<String> = args.iter().map(|a| a.to_string_lossy().into()).collect();
        assert!(!text.iter().any(|a| {
            let a = a.to_ascii_lowercase();
            a.contains("authorization") || a.contains("cookie") || a == "-u" || a == "-h"
        }));
        assert!(text.contains(&"--max-filesize".to_owned()));
    }

    #[test]
    fn progress_reads_the_part_file() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("a.bin");
        assert_eq!(progress(&dest, 10), (0, 10));
        std::fs::write(part_file(&dest), b"1234").unwrap();
        assert_eq!(progress(&dest, 10), (4, 10));
    }

    fn offer(dir: &Path) -> Offer {
        Offer {
            version: "1.1.0".into(),
            page_url: "https://example.test/v1.1.0".into(),
            asset: Some(served(dir, "coris.tar.gz", b"app")),
            sums: Some(served(dir, SUMS, b"sums")),
            signature: Some(served(dir, SIGNATURE, b"sig")),
        }
    }

    #[test]
    fn a_download_becomes_the_ready_update_and_names_its_install() {
        let dir = tempfile::tempdir().unwrap();
        let update = UpdateDir::new(&dir.path().join("data"));
        let files = update.download(&offer(dir.path())).unwrap();
        assert_eq!(std::fs::read(&files.asset).unwrap(), b"app");
        let info = ReadyInfo {
            version: "1.1.0".into(),
            asset: "coris.tar.gz".into(),
            sha256: "00".into(),
            kind: "linux-app".into(),
            target: PathBuf::from("/a/coris.app"),
            page_url: "https://example.test/v1.1.0".into(),
        };
        update.make_ready(&files, &info).unwrap();
        assert!(!update.downloads().exists());
        let (read, kept) = update.read_ready().unwrap();
        assert_eq!(read, info);
        assert_eq!(std::fs::read(&kept.asset).unwrap(), b"app");
        assert_eq!(std::fs::read(&kept.signature).unwrap(), b"sig");
        let mine = InstallKind::LinuxApp {
            folder: PathBuf::from("/a/coris.app"),
        };
        let other = InstallKind::LinuxApp {
            folder: PathBuf::from("/b/coris.app"),
        };
        assert!(info.belongs_to(&mine));
        assert!(!info.belongs_to(&other));
        // Kept by an AppImage of an earlier version (`056` data-model).
        let earlier = ReadyInfo {
            kind: "appimage".into(),
            ..info.clone()
        };
        assert!(!earlier.belongs_to(&mine));
        update.remove_ready();
        assert_eq!(update.read_ready(), None);
    }

    #[test]
    fn a_failed_download_leaves_no_folder() {
        let dir = tempfile::tempdir().unwrap();
        let update = UpdateDir::new(&dir.path().join("data"));
        let mut broken = offer(dir.path());
        broken.asset.as_mut().unwrap().url = url(&dir.path().join("missing"));
        assert!(update.download(&broken).is_err());
        assert!(!update.downloads().exists());
        broken.signature = None;
        assert!(update.download(&broken).is_err());
    }
}
