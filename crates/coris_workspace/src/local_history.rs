//! Local history (`034-timeline` US4): the text of each save the user makes
//! in the editor, kept in its own SQLite file in the user data directory and
//! never in the folder. A save holds the file's path, its time and its text,
//! nothing else (FR-004).
//!
//! The file is separate from `state.sqlite3`, whose connection the window
//! uses on the UI thread: this one is used from the background executor.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension as _, params};

use crate::StateError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS save (
  id      INTEGER PRIMARY KEY,
  path    TEXT NOT NULL,
  at      INTEGER NOT NULL,
  content TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS save_path_at ON save (path, at);
";

/// How much is kept (spec US4.3 as planned, research R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Saves kept per file, newest first.
    pub per_file: usize,
    /// Older saves are dropped.
    pub max_age: Duration,
    /// A larger text is not recorded.
    pub max_file_bytes: usize,
    /// Above this, the oldest saves of any file are dropped first.
    pub max_total_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_file: 50,
            max_age: Duration::from_secs(30 * 24 * 60 * 60),
            max_file_bytes: 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
        }
    }
}

/// One recorded save, without its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedVersion {
    pub id: i64,
    /// Unix milliseconds.
    pub at: i64,
}

pub struct LocalHistory {
    conn: Connection,
    limits: Limits,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl LocalHistory {
    /// Opens (creating when missing) `<dir>/local-history.sqlite3` and drops
    /// what the limits no longer allow.
    pub fn open(dir: &Path, limits: Limits) -> Result<Self, StateError> {
        std::fs::create_dir_all(dir).map_err(|source| StateError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        Self::initialised(Connection::open(dir.join("local-history.sqlite3"))?, limits)
    }

    /// A history forgotten on exit, for when the file cannot be opened.
    pub fn in_memory(limits: Limits) -> Self {
        let conn = Connection::open_in_memory().expect("in-memory SQLite opens");
        Self::initialised(conn, limits).expect("schema applies to an empty database")
    }

    fn initialised(conn: Connection, limits: Limits) -> Result<Self, StateError> {
        // Takes effect only before the first table is made.
        conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", 1)?;
        let history = Self { conn, limits };
        history.prune(now_ms())?;
        Ok(history)
    }

    /// Records a save of `path` at `at` (Unix ms). False when skipped: the
    /// text is over the size limit, the path is not UTF-8, or the text is the
    /// same as the file's newest record.
    pub fn record(&mut self, path: &Path, at: i64, text: &str) -> Result<bool, StateError> {
        let recorded = self.insert(path, at, text)?;
        if recorded {
            self.prune(at.max(now_ms()))?;
        }
        Ok(recorded)
    }

    /// Records many saves at once, each by the rules of [`Self::record`]
    /// (`072` R8).
    pub fn record_all(&mut self, saves: &[(PathBuf, String)], at: i64) -> Result<(), StateError> {
        self.conn.execute_batch("BEGIN")?;
        let all = saves
            .iter()
            .try_for_each(|(path, text)| self.insert(path, at, text).map(|_| ()));
        self.conn
            .execute_batch(if all.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        all?;
        self.prune(at.max(now_ms()))
    }

    fn insert(&self, path: &Path, at: i64, text: &str) -> Result<bool, StateError> {
        let Some(key) = path.to_str() else {
            return Ok(false);
        };
        if text.len() > self.limits.max_file_bytes {
            return Ok(false);
        }
        let newest: Option<String> = self
            .conn
            .query_row(
                "SELECT content FROM save WHERE path = ?1 ORDER BY at DESC, id DESC LIMIT 1",
                [key],
                |r| r.get(0),
            )
            .optional()?;
        if newest.as_deref() == Some(text) {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO save (path, at, content) VALUES (?1, ?2, ?3)",
            params![key, at, text],
        )?;
        self.conn.execute(
            "DELETE FROM save WHERE path = ?1 AND id NOT IN
               (SELECT id FROM save WHERE path = ?1 ORDER BY at DESC, id DESC LIMIT ?2)",
            params![key, self.limits.per_file as i64],
        )?;
        Ok(true)
    }

    /// Drops saves older than the age limit, then the oldest of any file
    /// while the total is over its limit.
    fn prune(&self, now: i64) -> Result<(), StateError> {
        let oldest = now - self.limits.max_age.as_millis() as i64;
        self.conn
            .execute("DELETE FROM save WHERE at < ?1", [oldest])?;
        let size = "SELECT COALESCE(SUM(LENGTH(CAST(content AS BLOB))), 0) FROM save";
        let mut total: i64 = self.conn.query_row(size, [], |r| r.get(0))?;
        let limit = self.limits.max_total_bytes as i64;
        if total > limit {
            let mut query = self
                .conn
                .prepare("SELECT id, LENGTH(CAST(content AS BLOB)) FROM save ORDER BY at, id")?;
            let rows: Vec<(i64, i64)> = query
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (id, bytes) in rows {
                if total <= limit {
                    break;
                }
                self.conn.execute("DELETE FROM save WHERE id = ?1", [id])?;
                total -= bytes;
            }
        }
        self.conn.execute_batch("PRAGMA incremental_vacuum;")?;
        Ok(())
    }

    /// The file's saves, newest first, without their text.
    pub fn versions(&self, path: &Path) -> Result<Vec<SavedVersion>, StateError> {
        let Some(key) = path.to_str() else {
            return Ok(Vec::new());
        };
        let mut query = self
            .conn
            .prepare("SELECT id, at FROM save WHERE path = ?1 ORDER BY at DESC, id DESC")?;
        let rows = query
            .query_map([key], |r| {
                Ok(SavedVersion {
                    id: r.get(0)?,
                    at: r.get(1)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// The text of one save; `None` once it was dropped.
    pub fn content(&self, id: i64) -> Result<Option<String>, StateError> {
        Ok(self
            .conn
            .query_row("SELECT content FROM save WHERE id = ?1", [id], |r| r.get(0))
            .optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn small() -> Limits {
        Limits {
            per_file: 3,
            max_age: Duration::from_millis(10 * DAY as u64),
            max_file_bytes: 10,
            max_total_bytes: 20,
        }
    }

    fn texts(h: &LocalHistory, path: &str) -> Vec<String> {
        h.versions(Path::new(path))
            .unwrap()
            .into_iter()
            .map(|v| h.content(v.id).unwrap().unwrap())
            .collect()
    }

    #[test]
    fn records_and_reads_back_newest_first() {
        let mut h = LocalHistory::in_memory(Limits::default());
        let now = now_ms();
        assert!(h.record(Path::new("/w/a.rs"), now, "one").unwrap());
        assert!(h.record(Path::new("/w/a.rs"), now + 1, "two").unwrap());
        assert!(h.record(Path::new("/w/b.rs"), now + 2, "other").unwrap());
        assert_eq!(texts(&h, "/w/a.rs"), ["two", "one"]);
        let v = h.versions(Path::new("/w/a.rs")).unwrap();
        assert_eq!(v[0].at, now + 1);
        assert_eq!(h.content(9_999).unwrap(), None);
    }

    #[test]
    fn many_saves_follow_the_rules_of_one() {
        let mut h = LocalHistory::in_memory(small());
        let now = now_ms();
        let save = |path: &str, text: &str| (PathBuf::from(path), text.to_owned());
        h.record(Path::new("/a"), now, "same").unwrap();
        h.record_all(
            &[
                save("/a", "same"),
                save("/b", "longer than ten"),
                save("/c", "1"),
                save("/c", "2"),
                save("/c", "3"),
                save("/c", "4"),
            ],
            now + 1,
        )
        .unwrap();
        assert_eq!(texts(&h, "/a"), ["same"]);
        assert!(texts(&h, "/b").is_empty());
        assert_eq!(texts(&h, "/c"), ["4", "3", "2"], "three per file");
        // The whole store is held to its size once, at the end.
        let many: Vec<_> = (0..5).map(|i| save(&format!("/{i}"), "12345678")).collect();
        h.record_all(&many, now + 2).unwrap();
        let kept: usize = (0..5).map(|i| texts(&h, &format!("/{i}")).len()).sum();
        assert_eq!(kept, 2);
        h.record_all(&[], now + 3).unwrap();
    }

    #[test]
    fn the_same_text_as_the_newest_and_large_texts_are_skipped() {
        let mut h = LocalHistory::in_memory(small());
        let now = now_ms();
        assert!(h.record(Path::new("/a"), now, "x").unwrap());
        assert!(!h.record(Path::new("/a"), now + 1, "x").unwrap());
        assert!(
            !h.record(Path::new("/a"), now + 2, "longer than ten")
                .unwrap()
        );
        assert!(h.record(Path::new("/a"), now + 3, "y").unwrap());
        assert!(h.record(Path::new("/a"), now + 4, "x").unwrap());
        assert_eq!(texts(&h, "/a"), ["x", "y", "x"]);
    }

    #[test]
    fn keeps_per_file_newest_and_drops_old_ones() {
        let mut h = LocalHistory::in_memory(small());
        let now = now_ms();
        for (i, t) in ["1", "2", "3", "4"].into_iter().enumerate() {
            h.record(Path::new("/a"), now + i as i64, t).unwrap();
        }
        assert_eq!(texts(&h, "/a"), ["4", "3", "2"]);

        h.record(Path::new("/b"), now - 20 * DAY, "old").unwrap();
        assert!(texts(&h, "/b").is_empty(), "older than max_age");
        h.record(Path::new("/b"), now - 5 * DAY, "fresh").unwrap();
        h.record(Path::new("/c"), now + 10 * DAY + 10, "later")
            .unwrap();
        assert!(
            texts(&h, "/b").is_empty(),
            "the newer save's time ages it out"
        );
    }

    #[test]
    fn the_oldest_saves_of_any_file_go_first_over_the_total() {
        let mut h = LocalHistory::in_memory(small());
        let now = now_ms();
        h.record(Path::new("/a"), now, "aaaaaaaa").unwrap();
        h.record(Path::new("/b"), now + 1, "bbbbbbbb").unwrap();
        h.record(Path::new("/c"), now + 2, "cccccccc").unwrap();
        assert!(texts(&h, "/a").is_empty());
        assert_eq!(texts(&h, "/b"), ["bbbbbbbb"]);
        assert_eq!(texts(&h, "/c"), ["cccccccc"]);
    }

    #[test]
    fn survives_reopening_and_ages_out_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let now = now_ms();
        {
            let mut h = LocalHistory::open(dir.path(), Limits::default()).unwrap();
            h.record(Path::new("/a"), now, "kept").unwrap();
            h.record(Path::new("/b"), now - 29 * DAY, "aging").unwrap();
        }
        assert!(dir.path().join("local-history.sqlite3").exists());
        let h = LocalHistory::open(dir.path(), Limits::default()).unwrap();
        assert_eq!(texts(&h, "/a"), ["kept"]);
        assert_eq!(texts(&h, "/b"), ["aging"]);
        drop(h);
        let shorter = Limits {
            max_age: Duration::from_millis(DAY as u64),
            ..Limits::default()
        };
        let h = LocalHistory::open(dir.path(), shorter).unwrap();
        assert!(texts(&h, "/b").is_empty());
        assert_eq!(texts(&h, "/a"), ["kept"]);
    }
}
