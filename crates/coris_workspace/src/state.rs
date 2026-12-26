//! Coris's own state: recent workspaces, each workspace's layout and the
//! folders the user trusts, in one SQLite file in the user data directory.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OpenFlags, params};

use crate::palette::{ItemKey, PALETTE_RECENT_LIMIT};
use crate::session_writer::{SessionRows, SessionWriter};
use crate::updates::UpdateRecord;
use crate::{Layout, WindowPlacement, WorkspaceKey, canonical};

const SCHEMA_VERSION: i64 = 20;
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
-- Version 2: agent sessions, saved as opaque JSON (027 research R7).
CREATE TABLE IF NOT EXISTS agent_session (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  position      INTEGER NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id)
);
-- Version 3: items opened through the command palette (008 research R6).
CREATE TABLE IF NOT EXISTS palette_recent (
  workspace_key TEXT NOT NULL,
  key           TEXT NOT NULL,
  opened_at     INTEGER NOT NULL,
  PRIMARY KEY (workspace_key, key)
);
-- Version 4: the windows open at quit, to reopen them (036 research R6).
CREATE TABLE IF NOT EXISTS open_window (
  position INTEGER PRIMARY KEY,
  key      TEXT NOT NULL UNIQUE,
  path     TEXT NOT NULL,
  focused  INTEGER NOT NULL
);
-- Version 5: where the window closed last was, for a window with no
-- workspace placement of its own (044).
CREATE TABLE IF NOT EXISTS last_window (
  id   INTEGER PRIMARY KEY CHECK (id = 0),
  json TEXT NOT NULL
);
-- Version 6: the user's choices about update versions and the last check
-- (045 research R6). Never a settings layer.
CREATE TABLE IF NOT EXISTS update_state (
  id   INTEGER PRIMARY KEY CHECK (id = 0),
  json TEXT NOT NULL
);
-- Version 7: the tasks a folder's build tool listed on Refresh, kept out of
-- the folder (033 research R6).
CREATE TABLE IF NOT EXISTS task_cache (
  folder TEXT NOT NULL,
  kind   TEXT NOT NULL,
  mtime  INTEGER NOT NULL,
  json   TEXT NOT NULL,
  PRIMARY KEY (folder, kind)
);
-- Version 8: the MCP servers the user trusted, by what they run (051
-- research R5). Never a settings layer.
CREATE TABLE IF NOT EXISTS mcp_trust (
  key        TEXT PRIMARY KEY,
  trusted_at INTEGER NOT NULL
);
-- Version 9: the target of the `coris` link last shown as gone (058).
CREATE TABLE IF NOT EXISTS command_link_notice (
  id     INTEGER PRIMARY KEY CHECK (id = 0),
  target TEXT NOT NULL
);
-- Version 10: per built-in agent, the last check of its adapter and the
-- version the user went back from (061 research R4).
CREATE TABLE IF NOT EXISTS adapter_state (
  agent_id TEXT PRIMARY KEY,
  json     TEXT NOT NULL
);
-- Version 11: per folder, the exact commands of its .coris/worktree.toml
-- the user approved (065 research R2). Never a settings layer.
CREATE TABLE IF NOT EXISTS worktree_commands (
  folder   TEXT PRIMARY KEY,
  commands TEXT NOT NULL
);
-- Version 12: where the folder dialog starts, the parent of the folder
-- picked last (067).
CREATE TABLE IF NOT EXISTS folder_dialog (
  id   INTEGER PRIMARY KEY CHECK (id = 0),
  path TEXT NOT NULL
);
-- Version 13: agent sessions in parts (070). `agent_session` keeps those
-- not changed since an earlier Coris saved them.
CREATE TABLE IF NOT EXISTS session_head (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  position      INTEGER NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id)
);
CREATE TABLE IF NOT EXISTS session_entry (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  ix            INTEGER NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, ix)
);
CREATE TABLE IF NOT EXISTS session_file (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  turn          INTEGER NOT NULL,
  path          TEXT NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, turn, path)
);
-- Version 14: a session's background tasks (073).
CREATE TABLE IF NOT EXISTS session_task (
  workspace_key TEXT NOT NULL,
  id            TEXT NOT NULL,
  task          TEXT NOT NULL,
  json          TEXT NOT NULL,
  PRIMARY KEY (workspace_key, id, task)
);
-- Version 15: per agent, the options it reported last, for a draft whose
-- agent has not answered (085 research R6). Nothing of a folder.
CREATE TABLE IF NOT EXISTS agent_options (
  agent_id TEXT PRIMARY KEY,
  json     TEXT NOT NULL
);
-- Version 16: per folder, the user's answer about the project's own
-- formatter (086 research R9). Forgotten with the folder's trust.
CREATE TABLE IF NOT EXISTS project_formatter (
  folder TEXT PRIMARY KEY,
  json   TEXT NOT NULL
);
-- Version 17: the MCP servers the user has as a browser, by what they run
-- (088 research R10). Never a settings layer.
CREATE TABLE IF NOT EXISTS mcp_browser (
  key TEXT PRIMARY KEY
);
-- Version 18: the hints the user closed for good (074 US6).
CREATE TABLE IF NOT EXISTS hint_closed (
  name TEXT PRIMARY KEY
);
-- Version 19: the folders where tests run after each turn of an agent, and
-- which (082 FR-002). Forgotten with the folder's trust.
CREATE TABLE IF NOT EXISTS tests_after_turn (
  folder TEXT PRIMARY KEY,
  choice TEXT NOT NULL
);
-- Version 20: what a folder brings for agents that the user allowed or
-- declined, by marks of `coris_project::brings` (091 FR-007). Marks only, no
-- contents. Forgotten with the folder's trust.
CREATE TABLE IF NOT EXISTS folder_contents (
  folder  TEXT NOT NULL,
  mark    TEXT NOT NULL,
  key     TEXT NOT NULL,
  allowed INTEGER NOT NULL,
  at      INTEGER NOT NULL,
  PRIMARY KEY (folder, mark)
);
";

/// The user's answer to one thing a folder brings for agents (`091`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderAnswer {
    pub mark: String,
    pub key: String,
    pub allowed: bool,
    /// Milliseconds since 1970.
    pub at: i64,
}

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
    #[error("open windows: {0}")]
    OpenWindows(&'static str),
    /// A session that could not be made into rows.
    #[error("{0}")]
    Session(String),
    /// Parts were given of a session that is not stored; save it whole.
    #[error("the session is not in the state database")]
    SessionMissing,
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

impl RecentWorkspace {
    /// A saved workspace (a `.coris-workspace` file), not a folder opened
    /// alone.
    pub fn is_workspace_file(&self) -> bool {
        self.key.as_str().starts_with("file:")
    }
}

/// One window that was open when Coris quit (`036`): the workspace it
/// showed, in opening order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    pub key: WorkspaceKey,
    /// The workspace file, or the folder.
    pub path: PathBuf,
    /// The window focused last; at most one.
    pub focused: bool,
}

/// One task of [`CachedTasks`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CachedTask {
    pub name: String,
    pub shown: String,
    pub command: String,
}

/// The tasks a build tool listed for a folder (`033`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedTasks {
    /// The source's kind, as the Tasks view names it.
    pub kind: String,
    /// The build file's modification time when listed, in seconds.
    pub mtime: i64,
    pub tasks: Vec<CachedTask>,
}

/// A session as it is stored; the JSON is opaque here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredSession {
    /// One text, as Coris wrote it before `070`.
    Old {
        id: String,
        json: String,
    },
    Parts {
        id: String,
        rows: SessionRows,
    },
}

impl StoredSession {
    pub fn id(&self) -> &str {
        match self {
            StoredSession::Old { id, .. } | StoredSession::Parts { id, .. } => id,
        }
    }
}

/// Where the database is, for each connection to it.
#[derive(Debug, Clone)]
pub(crate) struct Database {
    path: PathBuf,
    flags: OpenFlags,
}

impl Database {
    pub(crate) fn connect(&self) -> rusqlite::Result<Connection> {
        Connection::open_with_flags(&self.path, self.flags)
    }
}

pub struct StateStore {
    pub(crate) conn: Connection,
    database: Database,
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
        let mut database = Database {
            path: file,
            flags: OpenFlags::default(),
        };
        let conn = database.connect()?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            drop(conn);
            database.flags = OpenFlags::SQLITE_OPEN_READ_ONLY;
            return Ok(Self {
                conn: database.connect()?,
                database,
                read_only: true,
            });
        }
        // Reads do not wait for a session being saved, nor writes for more
        // than its transaction (`070` R6). Where the file system has no WAL,
        // SQLite keeps the journal it had. The session writers copy the log
        // back, off the interface's thread; what the last run left goes now.
        for pragma in [
            "PRAGMA journal_mode = WAL",
            "PRAGMA wal_autocheckpoint = 0",
            "PRAGMA wal_checkpoint(TRUNCATE)",
        ] {
            let _ = conn.query_row(pragma, [], |_| Ok(()));
        }
        Self::initialised(conn, database)
    }

    /// A store that is forgotten on exit, for when the file cannot be opened.
    pub fn in_memory() -> Self {
        // SQLite's shared in-memory file system: the session writers'
        // connections find the same database by its name.
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let database = Database {
            path: format!("file:/coris-{n}?vfs=memdb").into(),
            flags: OpenFlags::default(),
        };
        let conn = database.connect().expect("in-memory SQLite opens");
        Self::initialised(conn, database).expect("schema applies to an empty database")
    }

    fn initialised(conn: Connection, database: Database) -> Result<Self, StateError> {
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Ok(Self {
            conn,
            database,
            read_only: false,
        })
    }

    /// Writes this database's agent sessions, on a connection of its own.
    pub fn session_writer(&self) -> SessionWriter {
        SessionWriter::new(self.database.clone())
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

    /// The tasks saved for `folder`'s tool-listed sources. A row that does
    /// not read is left out.
    pub fn task_cache(&self, folder: &Path) -> Result<Vec<CachedTasks>, StateError> {
        let folder = canonical(folder);
        let mut statement = self
            .conn
            .prepare("SELECT kind, mtime, json FROM task_cache WHERE folder = ?1 ORDER BY kind")?;
        let rows = statement.query_map(params![folder.to_string_lossy()], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut cache = Vec::new();
        for row in rows {
            let (kind, mtime, json) = row?;
            if let Ok(tasks) = serde_json::from_str(&json) {
                cache.push(CachedTasks { kind, mtime, tasks });
            }
        }
        Ok(cache)
    }

    /// Saves what a tool listed, in place of what was saved for that kind.
    pub fn save_task_cache(&self, folder: &Path, cache: &CachedTasks) -> Result<(), StateError> {
        let folder = canonical(folder);
        self.conn.execute(
            "INSERT OR REPLACE INTO task_cache (folder, kind, mtime, json) VALUES (?1, ?2, ?3, ?4)",
            params![
                folder.to_string_lossy(),
                cache.kind,
                cache.mtime,
                serde_json::to_string(&cache.tasks)?
            ],
        )?;
        Ok(())
    }

    /// Whether the MCP server with this trust key (`coris_agent::mcp::trust_key`)
    /// was trusted (`051` FR-003).
    pub fn is_mcp_trusted(&self, key: &str) -> Result<bool, StateError> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM mcp_trust WHERE key = ?1",
                params![key],
                |_| Ok(()),
            )
            .is_ok())
    }

    /// Trusts the MCP server with this key, at `now` (Unix seconds).
    pub fn trust_mcp(&self, key: &str, now: i64) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO mcp_trust (key, trusted_at) VALUES (?1, ?2)",
            params![key, now],
        )?;
        Ok(())
    }

    /// Whether the user approved exactly `commands` (the config's
    /// `commands_key`) for `folder` (`065` FR-002).
    pub fn commands_approved(&self, folder: &Path, commands: &str) -> Result<bool, StateError> {
        let folder = canonical(folder);
        let Some(folder) = folder.to_str() else {
            return Ok(false);
        };
        let stored: Option<String> = self
            .conn
            .query_row(
                "SELECT commands FROM worktree_commands WHERE folder = ?1",
                params![folder],
                |r| r.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        Ok(stored.as_deref() == Some(commands))
    }

    /// The user approved `commands` for `folder`; a changed list asks again.
    pub fn approve_commands(&self, folder: &Path, commands: &str) -> Result<(), StateError> {
        let folder = canonical(folder);
        let Some(folder) = folder.to_str() else {
            return Ok(());
        };
        self.conn.execute(
            "INSERT OR REPLACE INTO worktree_commands (folder, commands) VALUES (?1, ?2)",
            params![folder, commands],
        )?;
        Ok(())
    }

    /// Where Open Folder and Add Folder to Workspace start: beside the
    /// folder picked last, while that place exists (`067`).
    pub fn folder_dialog_start(&self) -> Option<PathBuf> {
        let path: String = self
            .conn
            .query_row("SELECT path FROM folder_dialog", [], |r| r.get(0))
            .ok()?;
        Some(PathBuf::from(path)).filter(|path| path.is_dir())
    }

    /// `picked` was chosen in the folder dialog.
    pub fn save_folder_dialog(&self, picked: &Path) -> Result<(), StateError> {
        let start = picked.parent().unwrap_or(picked);
        self.conn.execute(
            "INSERT OR REPLACE INTO folder_dialog (id, path) VALUES (0, ?1)",
            params![start.to_string_lossy()],
        )?;
        Ok(())
    }

    /// The link target last shown as gone (`058`).
    pub fn command_link_notice(&self) -> Option<String> {
        self.conn
            .query_row("SELECT target FROM command_link_notice", [], |r| r.get(0))
            .ok()
    }

    pub fn save_command_link_notice(&self, target: &str) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO command_link_notice (id, target) VALUES (0, ?1)",
            params![target],
        )?;
        Ok(())
    }

    /// Whether the user has the MCP server with this key as a browser
    /// (`088` FR-004).
    pub fn is_browser(&self, key: &str) -> Result<bool, StateError> {
        Ok(self
            .conn
            .prepare("SELECT 1 FROM mcp_browser WHERE key = ?1")?
            .exists(params![key])?)
    }

    pub fn mark_browser(&self, key: &str) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO mcp_browser (key) VALUES (?1)",
            params![key],
        )?;
        Ok(())
    }

    /// Whether the user closed the hint with this name (`074` US6.2).
    pub fn is_hint_closed(&self, name: &str) -> Result<bool, StateError> {
        Ok(self
            .conn
            .prepare("SELECT 1 FROM hint_closed WHERE name = ?1")?
            .exists(params![name])?)
    }

    pub fn close_hint(&self, name: &str) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO hint_closed (name) VALUES (?1)",
            params![name],
        )?;
        Ok(())
    }

    /// Forgets the trust of the MCP server with this key, and that it is a
    /// browser.
    pub fn forget_mcp(&self, key: &str) -> Result<(), StateError> {
        for table in ["mcp_trust", "mcp_browser"] {
            self.conn
                .execute(&format!("DELETE FROM {table} WHERE key = ?1"), params![key])?;
        }
        Ok(())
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
            let tx = self.conn.unchecked_transaction()?;
            tx.execute("DELETE FROM trusted_folder WHERE path = ?1", params![path])?;
            // What the user agreed to run there goes with the trust, also in
            // the folders below that had it from this one.
            for table in ["project_formatter", "tests_after_turn", "folder_contents"] {
                let answered: Vec<String> = tx
                    .prepare(&format!("SELECT DISTINCT folder FROM {table}"))?
                    .query_map([], |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                for folder in answered {
                    if !self.is_trusted(Path::new(&folder))? {
                        tx.execute(
                            &format!("DELETE FROM {table} WHERE folder = ?1"),
                            params![folder],
                        )?;
                    }
                }
            }
            tx.commit()?;
        }
        Ok(())
    }

    /// Trusts `folder` with what the user saw it brings, both or neither
    /// (`091` FR-007).
    pub fn trust_with(&self, folder: &Path, seen: &[FolderAnswer]) -> Result<(), StateError> {
        let tx = self.conn.unchecked_transaction()?;
        self.set_trusted(folder, true)?;
        self.save_answers(folder, seen)?;
        Ok(tx.commit()?)
    }

    /// The user's answers about what a trusted `folder` brings. One that is
    /// not trusted, in this window or another, has none.
    pub fn answer_contents(
        &self,
        folder: &Path,
        answers: &[FolderAnswer],
    ) -> Result<(), StateError> {
        let tx = self.conn.unchecked_transaction()?;
        if self.is_trusted(folder)? {
            self.save_answers(folder, answers)?;
        }
        Ok(tx.commit()?)
    }

    fn save_answers(&self, folder: &Path, answers: &[FolderAnswer]) -> Result<(), StateError> {
        let folder = canonical(folder);
        let folder = folder.to_string_lossy();
        let mut save = self.conn.prepare(
            "INSERT OR REPLACE INTO folder_contents (folder, mark, key, allowed, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for answer in answers {
            let FolderAnswer { mark, key, .. } = answer;
            save.execute(params![folder, mark, key, answer.allowed, answer.at])?;
        }
        Ok(())
    }

    pub fn folder_answers(&self, folder: &Path) -> Result<Vec<FolderAnswer>, StateError> {
        let folder = canonical(folder);
        let mut found = self.conn.prepare(
            "SELECT mark, key, allowed, at FROM folder_contents WHERE folder = ?1 ORDER BY mark",
        )?;
        let rows = found.query_map(params![folder.to_string_lossy()], |r| {
            Ok(FolderAnswer {
                mark: r.get(0)?,
                key: r.get(1)?,
                allowed: r.get(2)?,
                at: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The user's answer about the project's formatter in `folder` (`086`);
    /// the JSON is opaque here.
    pub fn project_formatter(&self, folder: &Path) -> Option<String> {
        self.conn
            .query_row(
                "SELECT json FROM project_formatter WHERE folder = ?1",
                params![canonical(folder).to_str()?],
                |r| r.get(0),
            )
            .ok()
    }

    pub fn save_project_formatter(&self, folder: &Path, json: &str) -> Result<(), StateError> {
        self.conn.execute(
            "INSERT INTO project_formatter (folder, json) VALUES (?1, ?2)
             ON CONFLICT(folder) DO UPDATE SET json = excluded.json",
            params![canonical(folder).to_string_lossy(), json],
        )?;
        Ok(())
    }

    /// Which tests run after each turn in `folder` (`082`), as
    /// `coris_project::testing::Choice` names it. `None`: off.
    pub fn tests_after_turn(&self, folder: &Path) -> Option<String> {
        self.conn
            .query_row(
                "SELECT choice FROM tests_after_turn WHERE folder = ?1",
                params![canonical(folder).to_str()?],
                |r| r.get(0),
            )
            .ok()
    }

    pub fn save_tests_after_turn(
        &self,
        folder: &Path,
        choice: Option<&str>,
    ) -> Result<(), StateError> {
        let folder = canonical(folder);
        let folder = folder.to_string_lossy();
        match choice {
            Some(choice) => self.conn.execute(
                "INSERT INTO tests_after_turn (folder, choice) VALUES (?1, ?2)
                 ON CONFLICT(folder) DO UPDATE SET choice = excluded.choice",
                params![folder, choice],
            )?,
            None => self.conn.execute(
                "DELETE FROM tests_after_turn WHERE folder = ?1",
                params![folder],
            )?,
        };
        Ok(())
    }

    /// Replaces the windows to reopen at the next start with `windows`, in
    /// order. A workspace twice, or two focused windows, is refused.
    pub fn save_open_windows(&self, windows: &[OpenWindow]) -> Result<(), StateError> {
        let mut keys: Vec<&str> = windows.iter().map(|w| w.key.as_str()).collect();
        keys.sort_unstable();
        if keys.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(StateError::OpenWindows("a workspace is open twice"));
        }
        if windows.iter().filter(|w| w.focused).count() > 1 {
            return Err(StateError::OpenWindows("more than one focused window"));
        }
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM open_window", [])?;
        for (position, window) in windows.iter().enumerate() {
            let Some(path) = window.path.to_str() else {
                continue; // not stored; the workspace still opens
            };
            tx.execute(
                "INSERT INTO open_window (position, key, path, focused) VALUES (?1, ?2, ?3, ?4)",
                params![position as i64, window.key.as_str(), path, window.focused],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The windows saved by [`StateStore::save_open_windows`], in order.
    pub fn open_windows(&self) -> Result<Vec<OpenWindow>, StateError> {
        let mut statement = self
            .conn
            .prepare("SELECT key, path, focused FROM open_window ORDER BY position")?;
        let rows = statement.query_map([], |r| {
            Ok(OpenWindow {
                key: WorkspaceKey::from_stored(r.get(0)?),
                path: PathBuf::from(r.get::<_, String>(1)?),
                focused: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Remembers where the window closed last was (`044`).
    pub fn save_last_window(&self, placement: &WindowPlacement) -> Result<(), StateError> {
        let json = serde_json::to_string(placement)?;
        self.conn.execute(
            "INSERT INTO last_window (id, json) VALUES (0, ?1)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            params![json],
        )?;
        Ok(())
    }

    /// The placement saved by [`StateStore::save_last_window`]; one that no
    /// longer parses counts as none.
    pub fn last_window(&self) -> Result<Option<WindowPlacement>, StateError> {
        let json: Option<String> = self
            .conn
            .query_row("SELECT json FROM last_window", [], |r| r.get(0))
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        Ok(json.and_then(|json| serde_json::from_str(&json).ok()))
    }

    /// The update choices and last check (`045`); a missing, unreadable or
    /// absent row (a newer database) reads as empty.
    pub fn update_record(&self) -> UpdateRecord {
        self.conn
            .query_row("SELECT json FROM update_state", [], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default()
    }

    /// Saves the update choices; a read-only store saves nothing.
    pub fn save_update_record(&self, record: &UpdateRecord) -> Result<(), StateError> {
        if self.read_only {
            return Ok(());
        }
        let json = serde_json::to_string(record)?;
        self.conn.execute(
            "INSERT INTO update_state (id, json) VALUES (0, ?1)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json",
            params![json],
        )?;
        Ok(())
    }

    /// Gives `new` what is kept for `old`: its layout, agent sessions and
    /// palette recents, in place of any `new` had. `old` keeps its own.
    pub fn copy_workspace(&self, old: &WorkspaceKey, new: &WorkspaceKey) -> Result<(), StateError> {
        if old == new {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        forget_rows(&tx, new)?;
        for sql in [
            "INSERT INTO layout (key, json) SELECT ?2, json FROM layout WHERE key = ?1",
            "INSERT INTO agent_session (workspace_key, id, position, json)
             SELECT ?2, id, position, json FROM agent_session WHERE workspace_key = ?1",
            "INSERT INTO session_head (workspace_key, id, position, json)
             SELECT ?2, id, position, json FROM session_head WHERE workspace_key = ?1",
            "INSERT INTO session_entry (workspace_key, id, ix, json)
             SELECT ?2, id, ix, json FROM session_entry WHERE workspace_key = ?1",
            "INSERT INTO session_file (workspace_key, id, turn, path, json)
             SELECT ?2, id, turn, path, json FROM session_file WHERE workspace_key = ?1",
            "INSERT INTO session_task (workspace_key, id, task, json)
             SELECT ?2, id, task, json FROM session_task WHERE workspace_key = ?1",
            "INSERT INTO palette_recent (workspace_key, key, opened_at)
             SELECT ?2, key, opened_at FROM palette_recent WHERE workspace_key = ?1",
        ] {
            tx.execute(sql, params![old.as_str(), new.as_str()])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops everything kept for a workspace that is gone.
    pub fn forget_workspace(&self, key: &WorkspaceKey) -> Result<(), StateError> {
        let tx = self.conn.unchecked_transaction()?;
        forget_rows(&tx, key)?;
        tx.execute("DELETE FROM recent WHERE key = ?1", params![key.as_str()])?;
        tx.commit()?;
        Ok(())
    }

    /// What is known of one built-in agent's adapter (`061`); the JSON is
    /// opaque here. A missing row or table (a newer database) reads as none.
    pub fn adapter_state(&self, agent_id: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT json FROM adapter_state WHERE agent_id = ?1",
                params![agent_id],
                |r| r.get(0),
            )
            .ok()
    }

    /// Saves it; a read-only store saves nothing.
    pub fn save_adapter_state(&self, agent_id: &str, json: &str) -> Result<(), StateError> {
        if self.read_only {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO adapter_state (agent_id, json) VALUES (?1, ?2)
             ON CONFLICT(agent_id) DO UPDATE SET json = excluded.json",
            params![agent_id, json],
        )?;
        Ok(())
    }

    /// The options each agent reported last (`085`), as `(agent, json)`; the
    /// JSON is opaque here.
    pub fn agent_options(&self) -> Vec<(String, String)> {
        let read = || -> rusqlite::Result<Vec<(String, String)>> {
            self.conn
                .prepare("SELECT agent_id, json FROM agent_options")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect()
        };
        read().unwrap_or_default()
    }

    /// Saves them; a read-only store saves nothing.
    pub fn save_agent_options(&self, agent_id: &str, json: &str) -> Result<(), StateError> {
        if self.read_only {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO agent_options (agent_id, json) VALUES (?1, ?2)
             ON CONFLICT(agent_id) DO UPDATE SET json = excluded.json",
            params![agent_id, json],
        )?;
        Ok(())
    }

    /// The workspace's sessions, in both forms, in sidebar order.
    pub fn load_sessions(&self, key: &WorkspaceKey) -> Result<Vec<StoredSession>, StateError> {
        let mut found: Vec<(i64, StoredSession)> = Vec::new();
        let mut statement = self
            .conn
            .prepare("SELECT position, id, json FROM agent_session WHERE workspace_key = ?1")?;
        for row in statement.query_map(params![key.as_str()], |r| {
            Ok((
                r.get(0)?,
                StoredSession::Old {
                    id: r.get(1)?,
                    json: r.get(2)?,
                },
            ))
        })? {
            found.push(row?);
        }
        // A newer database may have no such tables.
        let Ok(mut heads) = self
            .conn
            .prepare("SELECT position, id, json FROM session_head WHERE workspace_key = ?1")
        else {
            return Ok(in_order(found));
        };
        let heads: Vec<(i64, String, String)> = heads
            .query_map(params![key.as_str()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<Result<_, _>>()?;
        let mut entries = self.conn.prepare(
            "SELECT ix, json FROM session_entry WHERE workspace_key = ?1 AND id = ?2 ORDER BY ix",
        )?;
        let mut files = self.conn.prepare(
            "SELECT turn, path, json FROM session_file WHERE workspace_key = ?1 AND id = ?2
             ORDER BY turn, path",
        )?;
        let mut tasks = self.conn.prepare(
            "SELECT task, json FROM session_task WHERE workspace_key = ?1 AND id = ?2
             ORDER BY task",
        )?;
        for (position, id, head) in heads {
            let entries: Vec<(usize, String)> = entries
                .query_map(params![key.as_str(), id], |r| {
                    Ok((r.get::<_, i64>(0)? as usize, r.get(1)?))
                })?
                .collect::<Result<_, _>>()?;
            let files = files
                .query_map(params![key.as_str(), id], |r| {
                    Ok((r.get(0)?, r.get(1)?, Some(r.get(2)?)))
                })?
                .collect::<Result<_, _>>()?;
            let rows = SessionRows {
                whole: true,
                head,
                len: entries.len(),
                entries,
                files,
                tasks: tasks
                    .query_map(params![key.as_str(), id], |r| {
                        Ok((r.get(0)?, Some(r.get(1)?)))
                    })?
                    .collect::<Result<_, _>>()?,
            };
            found.push((position, StoredSession::Parts { id, rows }));
        }
        Ok(in_order(found))
    }

    /// Puts `item` at the top of the workspace's palette recents, which keep
    /// the newest [`PALETTE_RECENT_LIMIT`]. A read-only store records
    /// nothing.
    pub fn touch_palette_recent(
        &self,
        key: &WorkspaceKey,
        item: &ItemKey,
    ) -> Result<(), StateError> {
        let Some(text) = item.to_text() else {
            return Ok(());
        };
        if self.read_only {
            return Ok(());
        }
        let next: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(opened_at), 0) + 1 FROM palette_recent WHERE workspace_key = ?1",
            params![key.as_str()],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "INSERT OR REPLACE INTO palette_recent (workspace_key, key, opened_at)
             VALUES (?1, ?2, ?3)",
            params![key.as_str(), text, next],
        )?;
        self.conn.execute(
            "DELETE FROM palette_recent WHERE workspace_key = ?1 AND key NOT IN
               (SELECT key FROM palette_recent WHERE workspace_key = ?1
                ORDER BY opened_at DESC LIMIT ?2)",
            params![key.as_str(), PALETTE_RECENT_LIMIT as i64],
        )?;
        Ok(())
    }

    /// The workspace's palette recents, newest first; entries that no longer
    /// parse are skipped.
    pub fn palette_recents(&self, key: &WorkspaceKey) -> Result<Vec<ItemKey>, StateError> {
        let mut statement = self.conn.prepare(
            "SELECT key FROM palette_recent WHERE workspace_key = ?1 ORDER BY opened_at DESC",
        )?;
        let rows = statement.query_map(params![key.as_str()], |r| r.get::<_, String>(0))?;
        Ok(rows
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .filter_map(|text| ItemKey::from_text(text))
            .collect())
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

/// Deletes the rows `copy_workspace` copies.
fn in_order(mut found: Vec<(i64, StoredSession)>) -> Vec<StoredSession> {
    found.sort_by(|(a, x), (b, y)| (a, x.id()).cmp(&(b, y.id())));
    found.into_iter().map(|(_, s)| s).collect()
}

fn forget_rows(conn: &Connection, key: &WorkspaceKey) -> Result<(), StateError> {
    for sql in [
        "DELETE FROM layout WHERE key = ?1",
        "DELETE FROM agent_session WHERE workspace_key = ?1",
        "DELETE FROM session_head WHERE workspace_key = ?1",
        "DELETE FROM session_entry WHERE workspace_key = ?1",
        "DELETE FROM session_file WHERE workspace_key = ?1",
        "DELETE FROM session_task WHERE workspace_key = ?1",
        "DELETE FROM palette_recent WHERE workspace_key = ?1",
    ] {
        conn.execute(sql, params![key.as_str()])?;
    }
    Ok(())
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
    fn approved_commands_are_kept_per_folder_until_they_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        let folder = dir.path().join("proj");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(!store.commands_approved(&folder, "pnpm i").unwrap());
        store.approve_commands(&folder, "pnpm i").unwrap();
        assert!(store.commands_approved(&folder, "pnpm i").unwrap());
        assert!(
            !store
                .commands_approved(&folder, "pnpm i\nrm -rf /")
                .unwrap()
        );
        assert!(!store.commands_approved(dir.path(), "pnpm i").unwrap());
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
        assert_eq!(version, 20);
        for table in [
            "recent",
            "layout",
            "trusted_folder",
            "agent_session",
            "palette_recent",
            "open_window",
            "last_window",
            "update_state",
            "task_cache",
            "mcp_trust",
            "command_link_notice",
            "worktree_commands",
            "folder_dialog",
            "session_head",
            "session_entry",
            "session_file",
            "session_task",
            "mcp_browser",
            "hint_closed",
            "tests_after_turn",
            "folder_contents",
        ] {
            store
                .conn
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |_| Ok(()))
                .unwrap();
        }
        assert!(!store.is_read_only());
    }

    #[test]
    fn a_version_1_database_migrates_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE recent (key TEXT PRIMARY KEY, path TEXT NOT NULL, name TEXT NOT NULL,
                   folder_count INTEGER NOT NULL, opened_at INTEGER NOT NULL);
                 CREATE TABLE layout (key TEXT PRIMARY KEY, json TEXT NOT NULL);
                 CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        save_parts(&store, &key, "s-1", 0, "one");
        assert_eq!(store.load_sessions(&key).unwrap().len(), 1);
    }

    fn window(name: &str, focused: bool) -> OpenWindow {
        let path = PathBuf::from(format!("/nowhere/{name}"));
        OpenWindow {
            key: WorkspaceKey::folder(&path),
            path,
            focused,
        }
    }

    #[test]
    fn open_windows_round_trip_in_order_and_a_save_replaces_the_last() {
        let store = StateStore::in_memory();
        assert!(store.open_windows().unwrap().is_empty());
        let first = [window("b", false), window("a", true), window("c", false)];
        store.save_open_windows(&first).unwrap();
        assert_eq!(store.open_windows().unwrap(), first);
        let second = [window("d", true)];
        store.save_open_windows(&second).unwrap();
        assert_eq!(store.open_windows().unwrap(), second);
        store.save_open_windows(&[]).unwrap();
        assert!(store.open_windows().unwrap().is_empty());
    }

    #[test]
    fn open_windows_refuse_a_workspace_twice_and_two_focused_and_keep_the_last_save() {
        let store = StateStore::in_memory();
        store.save_open_windows(&[window("a", true)]).unwrap();
        let twice = store.save_open_windows(&[window("b", false), window("b", false)]);
        assert!(matches!(twice, Err(StateError::OpenWindows(_))));
        let two = store.save_open_windows(&[window("b", true), window("c", true)]);
        assert!(matches!(two, Err(StateError::OpenWindows(_))));
        assert_eq!(store.open_windows().unwrap(), [window("a", true)]);
    }

    #[test]
    fn a_version_3_database_gains_the_open_window_table_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE recent (key TEXT PRIMARY KEY, path TEXT NOT NULL, name TEXT NOT NULL,
                   folder_count INTEGER NOT NULL, opened_at INTEGER NOT NULL);
                 CREATE TABLE layout (key TEXT PRIMARY KEY, json TEXT NOT NULL);
                 CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 CREATE TABLE agent_session (workspace_key TEXT NOT NULL, id TEXT NOT NULL,
                   position INTEGER NOT NULL, json TEXT NOT NULL, PRIMARY KEY (workspace_key, id));
                 CREATE TABLE palette_recent (workspace_key TEXT NOT NULL, key TEXT NOT NULL,
                   opened_at INTEGER NOT NULL, PRIMARY KEY (workspace_key, key));
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        assert!(store.open_windows().unwrap().is_empty());
        store.save_open_windows(&[window("a", true)]).unwrap();
        assert_eq!(store.open_windows().unwrap().len(), 1);
    }

    #[test]
    fn the_last_window_round_trips_and_a_version_4_database_gains_it() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        assert_eq!(store.last_window().unwrap(), None);
        let mut placement = WindowPlacement {
            x: 40.,
            y: 60.,
            width: 1200.,
            height: 800.,
            mode: crate::WindowMode::Maximized,
            display: Some("a-display".into()),
        };
        store.save_last_window(&placement).unwrap();
        assert_eq!(store.last_window().unwrap(), Some(placement.clone()));
        placement.width = 900.;
        placement.display = None;
        store.save_last_window(&placement).unwrap();
        assert_eq!(store.last_window().unwrap(), Some(placement));
    }

    #[test]
    fn a_version_5_database_gains_update_state() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 5;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        assert_eq!(store.update_record(), UpdateRecord::default());
    }

    fn gradle_cache(mtime: i64, names: &[&str]) -> CachedTasks {
        CachedTasks {
            kind: "Gradle".into(),
            mtime,
            tasks: names
                .iter()
                .map(|name| CachedTask {
                    name: name.to_string(),
                    shown: format!("Runs {name}"),
                    command: format!("./gradlew {name}"),
                })
                .collect(),
        }
    }

    #[test]
    fn a_task_cache_round_trips_per_folder_and_kind_and_is_replaced() {
        let store = StateStore::in_memory();
        let (a, b) = (Path::new("/nowhere/a"), Path::new("/nowhere/b"));
        assert!(store.task_cache(a).unwrap().is_empty());
        let gradle = gradle_cache(10, &["build", "test"]);
        let mix = CachedTasks {
            kind: "Mix".into(),
            ..gradle_cache(3, &["compile"])
        };
        store.save_task_cache(a, &gradle).unwrap();
        store.save_task_cache(a, &mix).unwrap();
        assert_eq!(store.task_cache(a).unwrap(), [gradle, mix.clone()]);
        assert!(store.task_cache(b).unwrap().is_empty());
        let newer = gradle_cache(20, &["assemble"]);
        store.save_task_cache(a, &newer).unwrap();
        assert_eq!(store.task_cache(a).unwrap(), [newer, mix.clone()]);
        // A row that does not read is left out.
        store
            .conn
            .execute(
                "UPDATE task_cache SET json = 'no' WHERE kind = 'Gradle'",
                [],
            )
            .unwrap();
        assert_eq!(store.task_cache(a).unwrap(), [mix]);
    }

    #[test]
    fn a_version_6_database_gains_the_task_cache() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 6;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        let cache = gradle_cache(1, &["build"]);
        store
            .save_task_cache(Path::new("/nowhere/a"), &cache)
            .unwrap();
        assert_eq!(store.task_cache(Path::new("/nowhere/a")).unwrap(), [cache]);
    }

    #[test]
    fn mcp_trust_is_kept_by_key_and_forgotten() {
        let store = StateStore::in_memory();
        assert!(!store.is_mcp_trusted("a").unwrap());
        store.trust_mcp("a", 1).unwrap();
        store.trust_mcp("a", 2).unwrap();
        assert!(store.is_mcp_trusted("a").unwrap());
        assert!(!store.is_mcp_trusted("b").unwrap());
        store.forget_mcp("a").unwrap();
        assert!(!store.is_mcp_trusted("a").unwrap());
    }

    #[test]
    fn a_browser_is_kept_by_key_and_forgotten_with_its_trust() {
        let store = StateStore::in_memory();
        store.trust_mcp("a", 1).unwrap();
        assert!(!store.is_browser("a").unwrap());
        store.mark_browser("a").unwrap();
        store.mark_browser("a").unwrap();
        assert!(store.is_browser("a").unwrap());
        assert!(!store.is_browser("b").unwrap());
        store.forget_mcp("a").unwrap();
        assert!(!store.is_browser("a").unwrap());
        assert!(!store.is_mcp_trusted("a").unwrap());
    }

    #[test]
    fn a_version_16_database_gains_the_browsers() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = StateStore::open(dir.path()).unwrap();
            store.trust_mcp("k", 1).unwrap();
            store
                .conn
                .execute_batch("DROP TABLE mcp_browser; PRAGMA user_version = 16;")
                .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_mcp_trusted("k").unwrap());
        store.mark_browser("k").unwrap();
        assert!(store.is_browser("k").unwrap());
    }

    #[test]
    fn a_version_17_database_gains_the_closed_hints() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = StateStore::open(dir.path()).unwrap();
            store.mark_browser("k").unwrap();
            store
                .conn
                .execute_batch("DROP TABLE hint_closed; PRAGMA user_version = 17;")
                .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_browser("k").unwrap());
        assert!(!store.is_hint_closed("github").unwrap());
        store.close_hint("github").unwrap();
        store.close_hint("github").unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_hint_closed("github").unwrap());
    }

    #[test]
    fn a_version_7_database_gains_mcp_trust() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 7;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        store.trust_mcp("k", 1).unwrap();
        assert!(store.is_mcp_trusted("k").unwrap());
    }

    /// A database of `051`: version 8, without the link's notice (`058`).
    #[test]
    fn version_8_gains_the_command_link_notice() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 8;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(!store.is_read_only());
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        assert_eq!(store.command_link_notice(), None);
        for target in ["/a/Coris.app", "/b/Coris.app"] {
            store.save_command_link_notice(target).unwrap();
            assert_eq!(store.command_link_notice().as_deref(), Some(target));
        }
    }

    #[test]
    fn the_folder_dialog_starts_beside_the_folder_picked_last() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        std::fs::create_dir_all(projects.join("api")).unwrap();
        let state = dir.path().join("state");
        let store = StateStore::open(&state).unwrap();
        assert_eq!(store.folder_dialog_start(), None);
        store.save_folder_dialog(&projects.join("api")).unwrap();
        drop(store);
        // The next run knows it too.
        let store = StateStore::open(&state).unwrap();
        assert_eq!(store.folder_dialog_start(), Some(projects.clone()));
        std::fs::remove_dir_all(&projects).unwrap();
        assert_eq!(store.folder_dialog_start(), None);
    }

    #[test]
    fn a_read_only_database_keeps_its_task_cache() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Path::new("/nowhere/a");
        {
            let store = StateStore::open(dir.path()).unwrap();
            store
                .save_task_cache(folder, &gradle_cache(1, &["build"]))
                .unwrap();
            store.conn.pragma_update(None, "user_version", 99).unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_read_only());
        assert!(
            store
                .save_task_cache(folder, &gradle_cache(2, &["test"]))
                .is_err()
        );
        assert_eq!(
            store.task_cache(folder).unwrap(),
            [gradle_cache(1, &["build"])]
        );
    }

    #[test]
    fn a_version_9_database_gains_the_adapter_state() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 9;").unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.adapter_state("codex"), None);
        store.save_adapter_state("codex", "1").unwrap();
        store.save_adapter_state("codex", "2").unwrap();
        store.save_adapter_state("claude-code", "3").unwrap();
        assert_eq!(store.adapter_state("codex").unwrap(), "2");
        // A newer database is read, not written.
        store.conn.pragma_update(None, "user_version", 99).unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        store.save_adapter_state("codex", "4").unwrap();
        assert_eq!(store.adapter_state("codex").unwrap(), "2");
    }

    #[test]
    fn a_version_14_database_gains_the_agent_options() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 14;").unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.agent_options().is_empty());
        store.save_agent_options("codex", "[1]").unwrap();
        store.save_agent_options("codex", "[2]").unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.agent_options(), [("codex".into(), "[2]".into())]);
    }

    #[test]
    fn a_version_15_database_gains_the_project_formatter() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 15;").unwrap();
        }
        let web = dir.path().join("web");
        std::fs::create_dir(&web).unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.project_formatter(&web), None);
        store.save_project_formatter(&web, "1").unwrap();
        store
            .save_project_formatter(&web.join("..").join("web"), "2")
            .unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.project_formatter(&web).as_deref(), Some("2"));
        assert_eq!(store.project_formatter(dir.path()), None);
    }

    #[test]
    fn a_version_18_database_gains_the_tests_after_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 18;").unwrap();
        }
        let web = dir.path().join("web");
        std::fs::create_dir(&web).unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.tests_after_turn(&web), None);
        store.save_tests_after_turn(&web, Some("changed")).unwrap();
        store.save_tests_after_turn(&web, Some("all")).unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.tests_after_turn(&web).as_deref(), Some("all"));
        // Another copy of the repository is another folder (`082` US2.6).
        assert_eq!(store.tests_after_turn(dir.path()), None);
        store.save_tests_after_turn(&web, None).unwrap();
        assert_eq!(store.tests_after_turn(&web), None);
    }

    /// `082` US2.4: it stays off when trust is given again.
    #[test]
    fn taking_trust_away_turns_off_the_tests_after_a_turn() {
        let dir = tempfile::tempdir().unwrap();
        let admin = dir.path().join("web/admin");
        let web = dir.path().join("web");
        std::fs::create_dir_all(&admin).unwrap();
        let store = StateStore::in_memory();
        store.set_trusted(&web, true).unwrap();
        for folder in [&web, &admin] {
            store.save_tests_after_turn(folder, Some("all")).unwrap();
        }
        store.set_trusted(&web, false).unwrap();
        store.set_trusted(&web, true).unwrap();
        assert_eq!(store.tests_after_turn(&web), None);
        assert_eq!(store.tests_after_turn(&admin), None);
    }

    /// `086` FR-007: with the trust of the folder, or of one above it.
    #[test]
    fn taking_trust_away_forgets_the_project_formatter() {
        let dir = tempfile::tempdir().unwrap();
        let [web, admin, api] = ["web", "web/admin", "api"].map(|d| dir.path().join(d));
        for d in [&admin, &api] {
            std::fs::create_dir_all(d).unwrap();
        }
        let store = StateStore::in_memory();
        store.set_trusted(&web, true).unwrap();
        store.set_trusted(&api, true).unwrap();
        for folder in [&web, &admin, &api] {
            store.save_project_formatter(folder, "1").unwrap();
        }
        store.set_trusted(&web, false).unwrap();
        assert_eq!(store.project_formatter(&web), None);
        assert_eq!(store.project_formatter(&admin), None);
        assert!(store.project_formatter(&api).is_some());
        // Still trusted through the folder above it: nothing is forgotten.
        store.set_trusted(dir.path(), true).unwrap();
        store.set_trusted(&api, false).unwrap();
        assert!(store.project_formatter(&api).is_some());
    }

    fn answer(mark: &str, allowed: bool) -> FolderAnswer {
        FolderAnswer {
            mark: mark.to_owned(),
            key: format!("key of {mark}"),
            allowed,
            at: 7,
        }
    }

    #[test]
    fn a_version_19_database_gains_what_a_folder_brings() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 19;").unwrap();
        }
        let web = dir.path().join("web");
        std::fs::create_dir(&web).unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.folder_answers(&web).unwrap(), []);
        store.trust_with(&web, &[answer("a", true)]).unwrap();
        // A later answer to the same replaces the first.
        store
            .answer_contents(&web, &[answer("a", false), answer("b", true)])
            .unwrap();
        drop(store);
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_trusted(&web).unwrap());
        assert_eq!(
            store.folder_answers(&web).unwrap(),
            [answer("a", false), answer("b", true)]
        );
        assert_eq!(store.folder_answers(dir.path()).unwrap(), []);
    }

    /// `091` FR-007: trust and what was seen are saved together or not.
    #[test]
    fn trust_with_what_was_seen_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let store = StateStore::in_memory();
        store
            .conn
            .execute_batch(
                "CREATE TRIGGER full BEFORE INSERT ON folder_contents WHEN NEW.mark = 'b'
                 BEGIN SELECT RAISE(ABORT, 'full'); END;",
            )
            .unwrap();
        let seen = [answer("a", true), answer("b", true)];
        store.trust_with(dir.path(), &seen).unwrap_err();
        assert!(!store.is_trusted(dir.path()).unwrap());
        assert_eq!(store.folder_answers(dir.path()).unwrap(), []);
    }

    #[test]
    fn taking_trust_away_forgets_what_a_folder_brings() {
        let dir = tempfile::tempdir().unwrap();
        let [web, admin, api] = ["web", "web/admin", "api"].map(|d| dir.path().join(d));
        for d in [&admin, &api] {
            std::fs::create_dir_all(d).unwrap();
        }
        let store = StateStore::in_memory();
        // Without trust there is nothing to answer.
        store.answer_contents(&admin, &[answer("a", true)]).unwrap();
        assert_eq!(store.folder_answers(&admin).unwrap(), []);
        let seen = [answer("a", true), answer("b", false)];
        store.trust_with(&web, &seen).unwrap();
        store.answer_contents(&admin, &seen).unwrap();
        store.trust_with(&api, &seen).unwrap();
        store.set_trusted(&web, false).unwrap();
        store.set_trusted(&web, true).unwrap();
        for folder in [&web, &admin] {
            assert_eq!(store.folder_answers(folder).unwrap(), []);
        }
        assert_eq!(store.folder_answers(&api).unwrap(), seen);
    }

    #[test]
    fn update_record_round_trip() {
        let store = StateStore::in_memory();
        let mut record = UpdateRecord::default();
        record.skip("1.1.0");
        record.dismiss("1.2.0", 5);
        record.fail("1.0.9", false);
        record.last_checked = Some(1_234);
        store.save_update_record(&record).unwrap();
        assert_eq!(store.update_record(), record);
        record.skipped = None;
        store.save_update_record(&record).unwrap();
        assert_eq!(store.update_record(), record);
    }

    #[test]
    fn a_bad_update_row_reads_as_empty() {
        let store = StateStore::in_memory();
        store
            .conn
            .execute(
                "INSERT INTO update_state (id, json) VALUES (0, 'not json')",
                [],
            )
            .unwrap();
        assert_eq!(store.update_record(), UpdateRecord::default());
    }

    #[test]
    fn a_read_only_database_keeps_defaults() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch("PRAGMA user_version = 99;").unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_read_only());
        assert_eq!(store.update_record(), UpdateRecord::default());
        let mut record = UpdateRecord::default();
        record.skip("1.1.0");
        store.save_update_record(&record).unwrap();
        assert_eq!(store.update_record(), UpdateRecord::default());
    }

    /// Saves a session whose head and one entry are `text`.
    fn save_parts(store: &StateStore, key: &WorkspaceKey, id: &str, position: i64, text: &str) {
        let writer = store.session_writer();
        let rows = SessionRows {
            whole: true,
            head: text.into(),
            len: 1,
            entries: vec![(0, text.into())],
            files: vec![(1, "/a".into(), Some(text.into()))],
            tasks: vec![("t".into(), Some(text.into()))],
        };
        writer.push(crate::session_writer::Job::Save {
            key: key.clone(),
            id: id.into(),
            position,
            rows: Box::new(move || Ok(rows)),
        });
        writer.run();
        writer.take_done().pop().unwrap().result.unwrap();
    }

    /// Saves a session as Coris did before `070`.
    fn save_old(conn: &Connection, key: &WorkspaceKey, id: &str, position: i64, json: &str) {
        conn.execute(
            "INSERT INTO agent_session (workspace_key, id, position, json) VALUES (?1, ?2, ?3, ?4)",
            params![key.as_str(), id, position, json],
        )
        .unwrap();
    }

    fn ids(store: &StateStore, key: &WorkspaceKey) -> Vec<String> {
        let all = store.load_sessions(key).unwrap();
        all.iter().map(|s| s.id().to_owned()).collect()
    }

    #[test]
    fn sessions_of_both_forms_load_in_order_per_workspace() {
        let store = StateStore::in_memory();
        let a = WorkspaceKey::folder(Path::new("/nowhere/a"));
        let b = WorkspaceKey::folder(Path::new("/nowhere/b"));
        save_parts(&store, &a, "s-3", 2, "three");
        save_old(&store.conn, &a, "s-2", 1, "two");
        save_parts(&store, &a, "s-1", 0, "one");
        save_parts(&store, &b, "s-9", 0, "other");
        assert_eq!(ids(&store, &a), ["s-1", "s-2", "s-3"]);
        assert_eq!(ids(&store, &b), ["s-9"]);
        assert!(matches!(
            &store.load_sessions(&a).unwrap()[1],
            StoredSession::Old { json, .. } if json == "two"
        ));
    }

    /// Every table of version 13 is there and only the tasks' is new.
    #[test]
    fn a_version_13_database_gains_the_tasks_and_keeps_its_sessions() {
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        let dir = tempfile::tempdir().unwrap();
        {
            let store = StateStore::open(dir.path()).unwrap();
            save_parts(&store, &key, "s-1", 0, "one");
            store
                .conn
                .execute_batch("DROP TABLE session_task; PRAGMA user_version = 13;")
                .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        let tasks = |store: &StateStore, key: &WorkspaceKey| {
            let mut all = store.load_sessions(key).unwrap();
            match all.pop().unwrap() {
                StoredSession::Parts { rows, .. } => rows.tasks,
                StoredSession::Old { .. } => panic!("an old session"),
            }
        };
        assert!(tasks(&store, &key).is_empty());
        save_parts(&store, &key, "s-1", 0, "two");
        let two = [("t".to_owned(), Some("two".to_owned()))];
        assert_eq!(tasks(&store, &key), two);
        // A workspace saved under a new name takes them along.
        let copy = WorkspaceKey::folder(Path::new("/nowhere/b"));
        store.copy_workspace(&key, &copy).unwrap();
        assert_eq!(tasks(&store, &copy), two);
        assert_eq!(tasks(&store, &key), two);
    }

    /// `070` US4: opening leaves the sessions of an earlier Coris alone.
    #[test]
    fn databases_of_versions_11_and_12_gain_the_parts_and_keep_their_sessions() {
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        for version in [11, 12] {
            let dir = tempfile::tempdir().unwrap();
            {
                let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
                conn.execute_batch(
                    "CREATE TABLE agent_session (workspace_key TEXT NOT NULL, id TEXT NOT NULL,
                       position INTEGER NOT NULL, json TEXT NOT NULL,
                       PRIMARY KEY (workspace_key, id));",
                )
                .unwrap();
                conn.pragma_update(None, "user_version", version).unwrap();
                save_old(&conn, &key, "s-1", 0, "one");
            }
            let store = StateStore::open(dir.path()).unwrap();
            assert!(!store.is_read_only());
            assert_eq!(
                store.load_sessions(&key).unwrap(),
                [StoredSession::Old {
                    id: "s-1".into(),
                    json: "one".into()
                }]
            );
            let mode: String = store
                .conn
                .query_row("PRAGMA journal_mode", [], |r| r.get(0))
                .unwrap();
            assert_eq!(mode, "wal");
        }
    }

    #[test]
    fn stores_in_memory_do_not_see_each_other() {
        let (one, two) = (StateStore::in_memory(), StateStore::in_memory());
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        save_parts(&one, &key, "s", 0, "x");
        assert_eq!(ids(&one, &key), ["s"]);
        assert!(ids(&two, &key).is_empty());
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
            collapsed_folders: vec!["/p/web".into()],
            selected: Some(("/p/api".into(), PathBuf::from("src/main.rs"))),
            ..Layout::default()
        };
        layout
            .extra
            .insert("later".into(), serde_json::json!({ "panes": 2 }));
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

    #[test]
    fn a_recent_entry_knows_whether_it_is_a_workspace_file() {
        let mut entry = recent("one", 1);
        entry.key = WorkspaceKey::file(Path::new("/nowhere/x.coris-workspace"));
        assert!(entry.is_workspace_file());
        entry.key = WorkspaceKey::folder(Path::new("/nowhere/x"));
        assert!(!entry.is_workspace_file());
    }

    #[test]
    fn palette_recents_move_to_the_top_and_keep_ten_per_workspace() {
        let store = StateStore::in_memory();
        let a = WorkspaceKey::folder(Path::new("/nowhere/a"));
        let b = WorkspaceKey::folder(Path::new("/nowhere/b"));
        let cmd = |i: usize| ItemKey::Command(format!("c{i}"));
        for i in 0..12 {
            store.touch_palette_recent(&a, &cmd(i)).unwrap();
        }
        store.touch_palette_recent(&a, &cmd(5)).unwrap();
        let recents = store.palette_recents(&a).unwrap();
        assert_eq!(recents.len(), PALETTE_RECENT_LIMIT);
        assert_eq!(recents[0], cmd(5));
        assert_eq!(recents[1], cmd(11));
        assert!(!recents.contains(&cmd(0)));
        assert_eq!(store.palette_recents(&b).unwrap(), []);
    }

    #[test]
    fn palette_recents_skip_entries_that_do_not_parse() {
        let store = StateStore::in_memory();
        let a = WorkspaceKey::folder(Path::new("/nowhere/a"));
        store
            .conn
            .execute(
                "INSERT INTO palette_recent VALUES (?1, 'bogus', 5)",
                params![a.as_str()],
            )
            .unwrap();
        store
            .touch_palette_recent(&a, &ItemKey::Session("s".into()))
            .unwrap();
        assert_eq!(
            store.palette_recents(&a).unwrap(),
            [ItemKey::Session("s".into())]
        );
    }

    #[test]
    fn a_version_2_database_gains_palette_recents() {
        let dir = tempfile::tempdir().unwrap();
        {
            let conn = Connection::open(dir.path().join("state.sqlite3")).unwrap();
            conn.execute_batch(
                "CREATE TABLE trusted_folder (path TEXT PRIMARY KEY);
                 INSERT INTO trusted_folder VALUES ('/kept');
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert_eq!(store.trusted_folders().unwrap(), [PathBuf::from("/kept")]);
        let key = WorkspaceKey::folder(Path::new("/nowhere/a"));
        let item = ItemKey::Command("app.open_settings".into());
        store.touch_palette_recent(&key, &item).unwrap();
        assert_eq!(store.palette_recents(&key).unwrap(), [item]);
    }

    #[test]
    fn a_workspaces_state_is_copied_and_forgotten() {
        let state = StateStore::in_memory();
        let [old, new, other] = ["old", "new", "other"].map(|n| recent(n, 1).key);
        let item = |name: &str| ItemKey::Session(name.to_owned());
        for (key, name) in [(&old, "old"), (&new, "new"), (&other, "other")] {
            let layout = Layout {
                sessions_width: Some(name.len() as f32),
                ..Layout::default()
            };
            state.save_layout(key, &layout).unwrap();
            save_parts(&state, key, name, 0, name);
            state.touch_palette_recent(key, &item(name)).unwrap();
            state.touch_recent(&recent(name, 1)).unwrap();
        }
        save_old(&state.conn, &old, "second", 1, "{ }");
        let kept = |key: &WorkspaceKey| {
            (
                state.load_layout(key).unwrap(),
                state.load_sessions(key).unwrap(),
                state.palette_recents(key).unwrap(),
            )
        };
        let (before, others) = (kept(&old), kept(&other));
        assert_eq!(before.1.len(), 2);

        state.copy_workspace(&old, &new).unwrap();
        assert_eq!(kept(&new), before, "in place of what it had");
        assert_eq!(kept(&old), before);
        state.copy_workspace(&old, &old).unwrap();
        assert_eq!(kept(&old), before);

        state.forget_workspace(&old).unwrap();
        assert_eq!(kept(&old), (None, Vec::new(), Vec::new()));
        assert_eq!(kept(&new), before);
        assert_eq!(kept(&other), others);
        let names: Vec<_> = state
            .recent(9)
            .unwrap()
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(names.len(), 2);
        assert!(!names.contains(&"old".to_owned()));
    }
}
