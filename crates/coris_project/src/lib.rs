//! One project folder: its file tree, ignore rules and change notifications.
//!
//! The Files tab reads a folder through [`read_dir`], keeps what it has read
//! in a [`FileTree`] (which knows nothing about the screen), and learns about
//! changes on disk from a [`Watcher`]. New files and folders are made by
//! [`create_entry`]; [`rename_entry`], [`trash_entry`] and [`reveal`] serve
//! the Explorer's context menu. Nothing here runs anything from the folder
//! on its own: the processes started are the system's file manager, by
//! [`reveal`], a worktree's setup commands, by [`worktree_setup`], and the
//! project's own formatter, by [`formatter`], each on the user's request
//! (setup only once the user trusted the folder and approved its commands, a
//! formatter only once they trusted the folder and agreed to it).

pub mod brings;
pub mod change;
mod create;
pub mod diagram;
pub mod doc;
pub mod edit;
mod entries;
pub mod files;
pub mod formatter;
mod ignore_rules;
pub mod indent;
pub mod listing;
pub mod media;
pub mod problems;
mod read;
pub mod references;
pub mod replace;
pub mod results;
pub mod search;
pub mod tasks;
pub mod testing;
mod tree;
mod watch;
pub mod worktree_config;
pub mod worktree_setup;

use std::ffi::OsString;
use std::path::PathBuf;

pub use create::{CreateError, NewEntry, create_entry};
pub use entries::{rename_entry, reveal, reveal_command, trash_entry};
pub use ignore_rules::IgnoreRules;
pub use read::{lone_dirs, read_dir};
pub use tree::{DirState, FileTree, RowKind, TreeRow};
pub use watch::Watcher;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
}

/// One child of a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub kind: EntryKind,
    /// For a symlink, the kind of what it points to; `None` when it is
    /// broken. Always `None` for other entries.
    pub target: Option<EntryKind>,
    /// Matched by ignore rules; shown dimmed, skipped by search.
    pub ignored: bool,
}

impl Entry {
    /// A directory, or a symlink to one.
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Directory
            || (self.kind == EntryKind::Symlink && self.target == Some(EntryKind::Directory))
    }
}

/// A change reported by the watcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FsEvent {
    /// The children of this absolute directory may have changed.
    DirChanged(PathBuf),
    /// Events were lost; every expanded directory should be read again.
    Error(String),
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
    #[error("cannot watch files: {0}")]
    Watch(String),
}
