//! One project folder: its file tree, change notifications and file contents.
//!
//! The file explorer and the editor read the tree through [`FileSystem`], so
//! they can be tested against an in-memory implementation. The real
//! implementation (`notify` for watching, `ignore` for `.gitignore` rules)
//! arrives with milestone M1.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
}

/// One entry of a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Path relative to the project root.
    pub path: PathBuf,
    pub kind: EntryKind,
    /// Excluded by `.gitignore` or similar; shown dimmed, skipped by search.
    pub ignored: bool,
}

/// A change reported by the file watcher. Paths are relative to the project root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsEvent {
    Created(PathBuf),
    Modified(PathBuf),
    Removed(PathBuf),
    Renamed { from: PathBuf, to: PathBuf },
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("path is outside the project: {0}")]
    OutsideProject(PathBuf),
}

/// File access for one project. All paths are relative to the project root.
pub trait FileSystem: Send + Sync {
    /// Lists the direct children of `dir`, directories first.
    fn read_dir(&self, dir: &Path) -> Result<Vec<Entry>, ProjectError>;
    fn read_to_string(&self, path: &Path) -> Result<String, ProjectError>;
    fn write(&self, path: &Path, contents: &str) -> Result<(), ProjectError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_system_is_object_safe() {
        fn _takes(_: &dyn FileSystem) {}
    }
}
