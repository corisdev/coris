//! Changes a server asks for, in Coris's own terms (`075` R1): for each
//! file the edits in bytes, and the text they were made for. Making them is
//! up to the window; nothing here writes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, Weak};
use std::time::SystemTime;

use serde_json::Value;

pub use crate::document::Edit;
use crate::server::Shared;

/// What a server sent and wants back as it was.
#[derive(Clone, Default, PartialEq)]
pub struct Raw(pub(crate) Value);

impl std::fmt::Debug for Raw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Raw")
    }
}

impl Eq for Raw {}

/// The edits of all files, made or refused as a whole.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// By path, each path once, none without edits.
    pub files: Vec<FileEdits>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEdits {
    /// Absolute.
    pub path: PathBuf,
    /// In bytes of the text they were made for, in text order, apart from
    /// each other.
    pub edits: Vec<Edit>,
    pub seen: Seen,
}

/// The text edits were made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// The open document, at this version.
    Open { version: i32 },
    /// The file on disk.
    Disk {
        modified: Option<SystemTime>,
        len: u64,
    },
}

/// Why a change is not made at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// It creates, renames or deletes files.
    FilesMoved,
    /// This file is not as it was when the server was asked.
    Stale(PathBuf),
    Unreadable(PathBuf),
    /// It edits the first line of this closed file, which starts with a byte
    /// order mark: servers differ in whether they count it. Open, the file's
    /// text is the one Coris sent, without it.
    Marked(PathBuf),
    /// Edits that overlap, or an address that is no file.
    Invalid,
    /// It needs a command the server does not run: another editor's.
    Foreign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeError {
    Refused(Refused),
    /// What the server said, or that it did not answer.
    Server(String),
}

/// The open documents and the time when a server was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub versions: HashMap<PathBuf, i32>,
    pub at: SystemTime,
}

/// The answer to a server that asked for a change. Dropped without one, it
/// says that nothing was changed.
pub struct ApplyReply {
    pub(crate) server: Weak<Mutex<Shared>>,
    pub(crate) id: Value,
    pub(crate) done: bool,
}

impl ApplyReply {
    pub fn applied(mut self) {
        self.answer(true);
    }

    fn answer(&mut self, applied: bool) {
        if !self.done {
            self.done = true;
            if let Some(server) = self.server.upgrade() {
                crate::server::answer_edit(&server, &self.id, applied);
            }
        }
    }
}

impl Drop for ApplyReply {
    fn drop(&mut self) {
        self.answer(false);
    }
}

impl std::fmt::Debug for ApplyReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApplyReply")
    }
}
