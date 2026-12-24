//! Reading and writing one text file for the editor.
//!
//! The editor holds the text with `\n` line endings and no byte order mark;
//! [`TextFormat`] remembers what the file had so [`write_text`] can put it
//! back. Nothing here starts a process or reads anything but the given path.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Files over this size are not opened.
pub const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
/// A NUL byte in this many leading bytes marks a binary file.
const BINARY_PROBE: usize = 8 * 1024;
pub(crate) const BOM: &str = "\u{feff}";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Eol {
    #[default]
    Lf,
    Crlf,
}

/// What the file looked like on disk, apart from its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextFormat {
    pub bom: bool,
    /// The dominant ending; a tie counts as `Lf`.
    pub eol: Eol,
    pub final_newline: bool,
}

/// Modified time and size, to tell whether a file changed under us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskVersion {
    pub modified: Option<SystemTime>,
    pub len: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskState {
    Same,
    Changed,
    Missing,
}

/// A file read for editing.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub text: String,
    pub format: TextFormat,
    pub disk: DiskVersion,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OpenError {
    #[error("{name} is a binary file.")]
    Binary { name: String },
    #[error("{name} is {size}; the limit is 5 MiB.")]
    TooLarge {
        name: String,
        size: String,
        limit: u64,
    },
    #[error("The encoding of {name} is not supported.")]
    NotUtf8 { name: String },
    #[error("{name} could not be read: {reason}.")]
    Io { name: String, reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{name} could not be saved: {reason}.")]
pub struct WriteError {
    pub name: String,
    pub reason: String,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A file size as Coris shows it: `812 B`, `48.2 KiB`, `3.1 MiB`.
pub fn human_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes as f64 >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    }
}

fn version_of(meta: &fs::Metadata) -> DiskVersion {
    DiskVersion {
        modified: meta.modified().ok(),
        len: meta.len(),
    }
}

/// The version of the file now on disk, `None` when it is missing.
pub fn disk_version(path: &Path) -> Option<DiskVersion> {
    fs::metadata(path).ok().map(|m| version_of(&m))
}

pub fn check_disk(path: &Path, known: &DiskVersion) -> DiskState {
    match disk_version(path) {
        None => DiskState::Missing,
        Some(v) if v == *known => DiskState::Same,
        Some(_) => DiskState::Changed,
    }
}

/// Reads `path` for editing, or says why it cannot be edited.
pub fn read_text(path: &Path) -> Result<Loaded, OpenError> {
    let name = file_name(path);
    let io = |e: std::io::Error| OpenError::Io {
        name: name.clone(),
        reason: e.to_string(),
    };
    let meta = fs::metadata(path).map_err(io)?;
    if !meta.is_file() {
        return Err(OpenError::Io {
            name,
            reason: "not a file".into(),
        });
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(OpenError::TooLarge {
            name,
            size: human_size(meta.len()),
            limit: MAX_FILE_BYTES,
        });
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    fs::File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(io)?;
    if is_binary(&bytes) {
        return Err(OpenError::Binary { name });
    }
    let raw = String::from_utf8(bytes).map_err(|_| OpenError::NotUtf8 { name })?;
    let (text, format) = normalize(&raw);
    Ok(Loaded {
        text,
        format,
        disk: version_of(&meta),
    })
}

/// Whether the first bytes of a file say it is not text.
pub(crate) fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_PROBE).any(|b| *b == 0)
}

/// The line ending most lines of a file have; a tie counts as `Lf`.
pub(crate) fn dominant_eol(raw: &str) -> Eol {
    let crlf = raw.matches("\r\n").count();
    let lf = raw.matches('\n').count() - crlf;
    if crlf > lf { Eol::Crlf } else { Eol::Lf }
}

/// The text as the editor holds it, with `\n` line ends and no byte order
/// mark, and what it had in the file.
pub fn normalize(raw: &str) -> (String, TextFormat) {
    let (bom, body) = match raw.strip_prefix(BOM) {
        Some(rest) => (true, rest),
        None => (false, raw),
    };
    let eol = dominant_eol(body);
    let text = body.replace("\r\n", "\n");
    let final_newline = text.ends_with('\n');
    (
        text,
        TextFormat {
            bom,
            eol,
            final_newline,
        },
    )
}

fn denormalize(text: &str, format: &TextFormat) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16 + 3);
    if format.bom {
        out.push_str(BOM);
    }
    match format.eol {
        Eol::Lf => out.push_str(text),
        Eol::Crlf => out.push_str(&text.replace('\n', "\r\n")),
    }
    out
}

/// Writes `text` over `path` atomically and returns the new disk version.
pub fn write_text(path: &Path, text: &str, format: &TextFormat) -> Result<DiskVersion, WriteError> {
    write_raw(path, denormalize(text, format).as_bytes(), true)
}

/// Writes `data` over `path` atomically and returns the new disk version;
/// `sync` waits until it is on the disk.
///
/// A symlink is followed so the link survives; the target's permissions are
/// kept; the file is never left half written.
pub(crate) fn write_raw(path: &Path, data: &[u8], sync: bool) -> Result<DiskVersion, WriteError> {
    let name = file_name(path);
    let fail = |e: std::io::Error| WriteError {
        name: name.clone(),
        reason: e.to_string(),
    };
    let target: PathBuf = match fs::canonicalize(path) {
        Ok(p) => p,
        Err(_) => path.to_path_buf(), // missing: create it
    };
    let dir = target.parent().ok_or_else(|| WriteError {
        name: name.clone(),
        reason: "no parent directory".into(),
    })?;
    let tmp = dir.join(format!(".{}.coris-tmp", file_name(&target)));
    if fs::metadata(&target).is_ok_and(|m| m.permissions().readonly()) {
        return Err(fail(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        )));
    }
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        if let Ok(meta) = fs::metadata(&target) {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        if sync {
            f.sync_all()?;
        }
        drop(f);
        fs::rename(&tmp, &target)
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(fail(e));
    }
    fs::metadata(&target).map(|m| version_of(&m)).map_err(fail)
}

/// Length and hash of the text last loaded or saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedMark {
    len: usize,
    hash: u64,
}

fn hash_of(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

impl SavedMark {
    pub fn new(text: &str) -> Self {
        Self {
            len: text.len(),
            hash: hash_of(text),
        }
    }

    /// True when `text` differs from the marked text. The hash is only
    /// computed when the lengths agree.
    pub fn is_modified(&self, text: &str) -> bool {
        text.len() != self.len || hash_of(text) != self.hash
    }
}

/// The language name the editor's highlighter knows for `path`, or `text`.
pub fn language_for(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match name.as_str() {
        "cargo.lock" => return "toml",
        "makefile" => return "text",
        _ => {}
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "rs" => "rust",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "mmd" | "mermaid" => "mermaid",
        "json" | "jsonc" => "json",
        "yml" | "yaml" => "yaml",
        "sh" | "bash" | "zsh" => "bash",
        "py" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "html" | "htm" => "html",
        "css" => "css",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        _ => "text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn sizes_read_in_bytes_kib_and_mib() {
        assert_eq!(human_size(812), "812 B");
        assert_eq!(human_size(49_357), "48.2 KiB");
        assert_eq!(human_size(3_250_586), "3.1 MiB");
    }

    fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    fn roundtrip(bytes: &[u8]) {
        let d = tempdir().unwrap();
        let p = put(d.path(), "f.txt", bytes);
        let l = read_text(&p).unwrap();
        write_text(&p, &l.text, &l.format).unwrap();
        assert_eq!(fs::read(&p).unwrap(), bytes);
    }

    #[test]
    fn reads_lf_and_records_format() {
        let d = tempdir().unwrap();
        let l = read_text(&put(d.path(), "a", b"a\nb\n")).unwrap();
        assert_eq!(l.text, "a\nb\n");
        assert_eq!(
            l.format,
            TextFormat {
                bom: false,
                eol: Eol::Lf,
                final_newline: true
            }
        );
    }

    #[test]
    fn reads_crlf_bom_and_no_final_newline() {
        let d = tempdir().unwrap();
        let l = read_text(&put(d.path(), "a", b"\xEF\xBB\xBFa\r\nb")).unwrap();
        assert_eq!(l.text, "a\nb");
        assert!(l.format.bom);
        assert_eq!(l.format.eol, Eol::Crlf);
        assert!(!l.format.final_newline);
    }

    #[test]
    fn mixed_endings_take_the_dominant_one_and_a_tie_is_lf() {
        let d = tempdir().unwrap();
        let l = read_text(&put(d.path(), "a", b"a\r\nb\r\nc\n")).unwrap();
        assert_eq!(l.format.eol, Eol::Crlf);
        let l = read_text(&put(d.path(), "b", b"a\r\nb\n")).unwrap();
        assert_eq!(l.format.eol, Eol::Lf);
    }

    #[test]
    fn empty_file_is_an_empty_buffer() {
        let d = tempdir().unwrap();
        let l = read_text(&put(d.path(), "a", b"")).unwrap();
        assert_eq!(l.text, "");
        assert!(!l.format.final_newline);
    }

    #[test]
    fn round_trips_are_byte_exact() {
        roundtrip(b"a\nb\n");
        roundtrip(b"a\r\nb\r\n");
        roundtrip(b"\xEF\xBB\xBFa\r\nb\r\n");
        roundtrip(b"no final newline");
        roundtrip(b"\xEF\xBB\xBFx\ny");
        roundtrip(b"");
    }

    #[test]
    fn refuses_binary_large_non_utf8_and_missing() {
        let d = tempdir().unwrap();
        let e = read_text(&put(d.path(), "b", b"ab\0cd")).unwrap_err();
        assert!(matches!(e, OpenError::Binary { .. }));
        assert_eq!(e.to_string(), "b is a binary file.");
        let big = vec![b'a'; MAX_FILE_BYTES as usize + 1];
        let e = read_text(&put(d.path(), "big", &big)).unwrap_err();
        assert!(matches!(e, OpenError::TooLarge { .. }));
        assert!(e.to_string().contains("limit is 5 MiB"));
        let e = read_text(&put(d.path(), "u", b"\xff\xfe\xfa")).unwrap_err();
        assert!(matches!(e, OpenError::NotUtf8 { .. }));
        let e = read_text(&d.path().join("nope")).unwrap_err();
        assert!(matches!(e, OpenError::Io { .. }));
        let e = read_text(d.path()).unwrap_err();
        assert!(matches!(e, OpenError::Io { .. }));
    }

    #[test]
    fn exactly_the_limit_is_accepted() {
        let d = tempdir().unwrap();
        let ok = vec![b'a'; MAX_FILE_BYTES as usize];
        assert!(read_text(&put(d.path(), "ok", &ok)).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn write_keeps_symlink_and_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let d = tempdir().unwrap();
        let real = put(d.path(), "real.sh", b"old\n");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        let link = d.path().join("link.sh");
        symlink(&real, &link).unwrap();
        write_text(&link, "new\n", &TextFormat::default()).unwrap();
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_to_string(&real).unwrap(), "new\n");
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[test]
    fn write_leaves_no_temp_file_and_fails_cleanly() {
        let d = tempdir().unwrap();
        let p = put(d.path(), "a.txt", b"x");
        write_text(&p, "y", &TextFormat::default()).unwrap();
        let names: Vec<_> = fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1);
        let missing_dir = d.path().join("gone/deeper/a.txt");
        let e = write_text(&missing_dir, "y", &TextFormat::default()).unwrap_err();
        assert!(e.to_string().starts_with("a.txt could not be saved"));
    }

    #[cfg(unix)]
    #[test]
    fn raw_bytes_are_written_as_they_are_without_a_sync() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempdir().unwrap();
        let p = put(d.path(), "a.sh", b"x");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        write_raw(&p, b"a\r\nb\n", false).unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"a\r\nb\n");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o755
        );
        fs::set_permissions(&p, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(write_raw(&p, b"y", false).is_err());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_read_only_file_is_not_overwritten() {
        let d = tempdir().unwrap();
        let p = put(d.path(), "ro.txt", b"keep");
        let mut perms = fs::metadata(&p).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&p, perms).unwrap();
        let e = write_text(&p, "new", &TextFormat::default()).unwrap_err();
        assert!(e.to_string().starts_with("ro.txt could not be saved"));
        assert_eq!(fs::read_to_string(&p).unwrap(), "keep");
    }

    #[test]
    fn write_creates_a_missing_file() {
        let d = tempdir().unwrap();
        let p = d.path().join("new.txt");
        write_text(&p, "hi", &TextFormat::default()).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "hi");
    }

    #[test]
    fn check_disk_tells_same_changed_and_missing() {
        let d = tempdir().unwrap();
        let p = put(d.path(), "a", b"one");
        let l = read_text(&p).unwrap();
        assert_eq!(check_disk(&p, &l.disk), DiskState::Same);
        fs::write(&p, b"longer text").unwrap();
        assert_eq!(check_disk(&p, &l.disk), DiskState::Changed);
        let v = write_text(&p, "mine", &TextFormat::default()).unwrap();
        assert_eq!(check_disk(&p, &v), DiskState::Same);
        fs::remove_file(&p).unwrap();
        assert_eq!(check_disk(&p, &v), DiskState::Missing);
    }

    #[test]
    fn saved_mark_follows_the_text() {
        let m = SavedMark::new("abc");
        assert!(!m.is_modified("abc"));
        assert!(m.is_modified("abd"));
        assert!(m.is_modified("abcd"));
        assert!(!m.is_modified("abc"));
    }

    #[test]
    fn language_table() {
        let l = |s: &str| language_for(Path::new(s));
        assert_eq!(l("src/main.rs"), "rust");
        assert_eq!(l("Cargo.toml"), "toml");
        assert_eq!(l("Cargo.lock"), "toml");
        assert_eq!(l("README.MD"), "markdown");
        assert_eq!(l("flow.mmd"), "mermaid");
        assert_eq!(l("flow.mermaid"), "mermaid");
        assert_eq!(l("a.yml"), "yaml");
        assert_eq!(l("a.unknown"), "text");
        assert_eq!(l("noext"), "text");
    }

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn one_mib_reads_fast_and_the_modified_check_is_cheap() {
        let d = tempdir().unwrap();
        let body = "fn main() {}\n".repeat(80_000);
        let p = put(d.path(), "big.rs", body.as_bytes());
        let t = std::time::Instant::now();
        let l = read_text(&p).unwrap();
        assert!(t.elapsed().as_millis() < 300, "read {:?}", t.elapsed());
        let m = SavedMark::new(&l.text);
        let t = std::time::Instant::now();
        assert!(!m.is_modified(&l.text));
        assert!(t.elapsed().as_millis() < 5, "check {:?}", t.elapsed());
    }
}
