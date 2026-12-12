//! Coris's own state: recent workspaces, each workspace's layout and the
//! folders the user trusts, in one SQLite file in the user data directory.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags, params};

use crate::{Layout, WorkspaceKey, canonical};

const SCHEMA_VERSION: i64 = 1;
const RECENT_LIMIT: usize = 20;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS recent (
  key          TEXT PRIMARY KEY,
  path         TEXT NOT NULL,
  name         TEXT NOT NULL,
  folder_count INTEGER NOT NULL,
  opened_at    INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS layout (
  key  TEXT PRIMARY KEY,
  json TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS trusted_folder (
  path TEXT PRIMARY KEY
);
";

#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("state database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("state database folder {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("layout: {0}")]
    Layout(#[from] serde_json::Error),
}

/// One workspace in the recent list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentWorkspace {
    pub key: WorkspaceKey,
    /// The workspace file, or the folder.
    pub path: PathBuf,
    pub name: String,
    pub folder_count: u32,
    /// Unix seconds.
    pub opened_at: i64,
}

pub struct StateStore {
    conn: Connection,
    read_only: bool,
}

impl StateStore {
    /// Opens (creating when missing) `<dir>/state.sqlite3`. A database
    /// written by a newer Coris is opened read-only.
    pub fn open(dir: &Path) -> Result<Self, StateError> {
        std::fs::create_dir_all(dir).map_err(|source| StateError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let file = dir.join("state.sqlite3");
        let conn = Connection::open(&file)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            drop(conn);
            let conn = Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            return Ok(Self {
                conn,
                read_only: true,
            });
        }
        Self::initialised(conn)
    }

    /// A store that is forgotten on exit, for when the file cannot be opened.
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory().expect("in-memory SQLite opens");
        Self::initialised(conn).expect("schema applies to an empty database")
    }

    fn initialised(conn: Connection) -> Result<Self, StateError> {
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self {
            conn,
            read_only: false,
        })
    }

    /// True when the database came from a newer Coris: reads work, writes fail.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Puts `entry` at the top of the recent list, which keeps the last 20.
    pub fn touch_recent(&self, entry: &RecentWorkspace) -> Result<(), StateError> {
        let Some(path) = entry.path.to_str() else {
            return Ok(()); // not stored; the workspace still opens
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO recent (key, path, name, folder_count, opened_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                entry.key.as_str(),
                path,
                entry.name,
                entry.folder_count,
                entry.opened_at
            ],
        )?;
        self.conn.execute(
            "DELETE FROM recent WHERE key NOT IN
               (SELECT key FROM recent ORDER BY opened_at DESC, rowid DESC LIMIT ?1)",
            params![RECENT_LIMIT as i64],
        )?;
        Ok(())
    }

    /// The most recently opened first.
    pub fn recent(&self, limit: usize) -> Result<Vec<RecentWorkspace>, StateError> {
        let mut statement = self.conn.prepare(
            "SELECT key, path, name, folder_count, opened_at FROM recent
             ORDER BY opened_at DESC, rowid DESC LIMIT ?1",
        )?;
        let rows = statement.query_map(params![limit as i64], |r| {
            Ok(RecentWorkspace {
                key: WorkspaceKey::from_stored(r.get(0)?),
                path: PathBuf::from(r.get::<_, String>(1)?),
                name: r.get(2)?,
                folder_count: r.get(3)?,
                opened_at: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn forget_recent(&self, key: &WorkspaceKey) -> Result<(), StateError> {
        self.conn
            .execute("DELETE FROM recent WHERE key = ?1", params![key.as_str()])?;
        Ok(())
    }

    pub fn save_layout(&self, key: &WorkspaceKey, layout: &Layout) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO layout (key, json) VALUES (?1, ?2)",
            params![key.as_str(), serde_json::to_string(layout)?],
        )?;
        Ok(())
    }

    pub fn load_layout(&self, key: &WorkspaceKey) -> Result<Option<Layout>, StateError> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT json FROM layout WHERE key = ?1",
                params![key.as_str()],
                |r| r.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        json.map(|j| serde_json::from_str(&j))
            .transpose()
            .map_err(Into::into)
    }

    /// Trusted when `path` or a folder above it was marked trusted.
    pub fn is_trusted(&self, path: &Path) -> Result<bool, StateError> {
        for dir in canonical(path).ancestors() {
            let Some(dir) = dir.to_str() else { continue };
            let found = self
                .conn
                .query_row(
                    "SELECT 1 FROM trusted_folder WHERE path = ?1",
                    params![dir],
                    |_| Ok(()),
                )
                .is_ok();
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn set_trusted(&self, folder: &Path, trusted: bool) -> Result<(), StateError> {
        let folder = canonical(folder);
        let Some(path) = folder.to_str() else {
            return Ok(());
        };
        if trusted {
            self.conn.execute(
                "INSERT OR IGNORE INTO trusted_folder (path) VALUES (?1)",
                params![path],
            )?;
        } else {
            self.conn
                .execute("DELETE FROM trusted_folder WHERE path = ?1", params![path])?;
        }
        Ok(())
    }

    pub fn trusted_folders(&self) -> Result<Vec<PathBuf>, StateError> {
        let mut statement = self
            .conn
            .prepare("SELECT path FROM trusted_folder ORDER BY path")?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(PathBuf::from)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayoutTab;

    fn recent(name: &str, at: i64) -> RecentWorkspace {
        RecentWorkspace {
            key: WorkspaceKey::folder(Path::new(&format!("/nowhere/{name}"))),
            path: PathBuf::from(format!("/nowhere/{name}")),
            name: name.into(),
            folder_count: 1,
            opened_at: at,
        }
    }

    #[test]
    fn the_schema_is_created_with_its_version() {
        let dir = tempfile::tempdir().unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        assert!(dir.path().join("state.sqlite3").exists());
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1);
        for table in ["recent", "layout", "trusted_folder"] {
            store
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |_| Ok(()))
                .unwrap();
        }
        assert!(!store.is_read_only());
    }

    #[test]
    fn opening_again_keeps_what_was_stored() {
        let dir = tempfile::tempdir().unwrap();
        StateStore::open(dir.path())
            .unwrap()
            .touch_recent(&recent("a", 1))
            .unwrap();
        let again = StateStore::open(dir.path()).unwrap();
        assert_eq!(again.recent(10).unwrap().len(), 1);
    }

    #[test]
    fn touching_moves_an_entry_to_the_top_and_keeps_twenty() {
        let store = StateStore::in_memory();
        for i in 0..25 {
            store.touch_recent(&recent(&format!("w{i}"), i)).unwrap();
        }
        let list = store.recent(100).unwrap();
        assert_eq!(list.len(), 20);
        assert_eq!(list[0].name, "w24");
        assert_eq!(list[19].name, "w5");
        store.touch_recent(&recent("w10", 100)).unwrap();
        let list = store.recent(100).unwrap();
        assert_eq!(list[0].name, "w10");
        assert_eq!(list.iter().filter(|r| r.name == "w10").count(), 1);
        assert_eq!(store.recent(3).unwrap().len(), 3);
    }

    #[test]
    fn a_forgotten_workspace_is_gone() {
        let store = StateStore::in_memory();
        let entry = recent("a", 1);
        store.touch_recent(&entry).unwrap();
        store.forget_recent(&entry.key).unwrap();
        assert!(store.recent(10).unwrap().is_empty());
    }

    #[test]
    fn a_database_from_a_newer_coris_opens_read_only() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = StateStore::open(dir.path()).unwrap();
            store.touch_recent(&recent("a", 1)).unwrap();
            store.conn.pragma_update(None, "user_version", 99).unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_read_only());
        assert_eq!(store.recent(10).unwrap().len(), 1);
        assert!(store.touch_recent(&recent("b", 2)).is_err());
    }

    #[test]
    fn a_layout_round_trips_and_an_unknown_key_has_none() {
        let store = StateStore::in_memory();
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        assert_eq!(store.load_layout(&key).unwrap(), None);
        let mut layout = Layout {
            right_tab: LayoutTab::Changes,
            expanded: vec![("/p/api".into(), PathBuf::from("src/routes"))],
            selected: Some(("/p/api".into(), PathBuf::from("src/main.rs"))),
            ..Layout::default()
        };
        layout
            .extra
            .insert("split".into(), serde_json::json!({ "panes": 2 }));
        store.save_layout(&key, &layout).unwrap();
        assert_eq!(store.load_layout(&key).unwrap(), Some(layout.clone()));
        layout.right_tab = LayoutTab::Files;
        store.save_layout(&key, &layout).unwrap();
        assert_eq!(
            store.load_layout(&key).unwrap().unwrap().right_tab,
            LayoutTab::Files
        );
        let other = WorkspaceKey::folder(Path::new("/nowhere/b"));
        assert_eq!(store.load_layout(&other).unwrap(), None);
    }

    #[test]
    fn trust_covers_a_folder_and_what_is_below_it_but_not_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let api = dir.path().join("api");
        let sub = api.join("src");
        let web = dir.path().join("web");
        for d in [&sub, &web] {
            std::fs::create_dir_all(d).unwrap();
        }
        let store = StateStore::in_memory();
        assert!(!store.is_trusted(&api).unwrap());
        store.set_trusted(&api, true).unwrap();
        assert!(store.is_trusted(&api).unwrap());
        assert!(store.is_trusted(&sub).unwrap());
        assert!(!store.is_trusted(&web).unwrap());
        assert!(!store.is_trusted(dir.path()).unwrap());
        assert_eq!(store.trusted_folders().unwrap(), [canonical(&api)]);
        // Spelled another way, it is the same folder.
        store
            .set_trusted(&api.join("..").join("api"), true)
            .unwrap();
        assert_eq!(store.trusted_folders().unwrap().len(), 1);
        store.set_trusted(&api, false).unwrap();
        assert!(!store.is_trusted(&sub).unwrap());
        assert!(store.trusted_folders().unwrap().is_empty());
    }
}
