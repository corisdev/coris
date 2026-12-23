//! Writes agent sessions to the state database beside the interface (`070`):
//! an ordered queue and a connection of its own, used from the background
//! executor. The window drains the same queue itself when it must wait.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension as _, Transaction, TransactionBehavior, params};

use crate::state::Database;
use crate::{StateError, WorkspaceKey};

/// A whole save writes about this much in one transaction, so that other
/// writers do not wait long (research R7).
const BATCH_BYTES: usize = 1024 * 1024;

/// What a save writes of a session, or what is stored of it; the JSON is
/// opaque here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionRows {
    /// Every part is here; what is stored is replaced.
    pub whole: bool,
    pub head: String,
    /// The entries the session has: rows at or past it are deleted.
    pub len: usize,
    pub entries: Vec<(usize, String)>,
    /// By turn and path; `None` deletes the row.
    pub files: Vec<(u32, String, Option<String>)>,
    /// Background tasks by id; `None` deletes the row (`073`).
    pub tasks: Vec<(String, Option<String>)>,
}

/// Makes a save's rows, off the interface's thread.
pub type PrepareRows = Box<dyn FnOnce() -> Result<SessionRows, String> + Send>;

pub enum Job {
    Save {
        key: WorkspaceKey,
        id: String,
        position: i64,
        rows: PrepareRows,
    },
    Delete {
        key: WorkspaceKey,
        id: String,
    },
}

/// How a job ended.
#[derive(Debug)]
pub struct Done {
    pub id: String,
    pub deletion: bool,
    pub result: Result<(), StateError>,
}

/// See the module; made by [`crate::StateStore::session_writer`].
pub struct SessionWriter {
    database: Database,
    /// Opened by the first job. Held while a job is written.
    conn: Mutex<Option<Connection>>,
    jobs: Mutex<VecDeque<Job>>,
    done: Mutex<Vec<Done>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SessionWriter {
    pub(crate) fn new(database: Database) -> Self {
        Self {
            database,
            conn: Mutex::new(None),
            jobs: Mutex::default(),
            done: Mutex::default(),
        }
    }

    /// Queues a job; never waits for a write.
    pub fn push(&self, job: Job) {
        lock(&self.jobs).push_back(job);
    }

    /// Writes every queued job, in order. On return each job queued before
    /// the call was written or failed, also those another thread took.
    pub fn run(&self) {
        let mut conn = lock(&self.conn);
        loop {
            // Not in the `while let`, which would hold the queue's lock.
            let Some(job) = lock(&self.jobs).pop_front() else {
                return;
            };
            let done = self.write(&mut conn, job);
            lock(&self.done).push(done);
        }
    }

    /// How the jobs written since the last call ended.
    pub fn take_done(&self) -> Vec<Done> {
        std::mem::take(&mut lock(&self.done))
    }

    fn write(&self, conn: &mut Option<Connection>, job: Job) -> Done {
        let (id, deletion) = match &job {
            Job::Save { id, .. } => (id.clone(), false),
            Job::Delete { id, .. } => (id.clone(), true),
        };
        let result = self.connected(conn).and_then(|conn| match job {
            Job::Save {
                key,
                id,
                position,
                rows,
            } => {
                let rows = rows().map_err(StateError::Session)?;
                let place = Place {
                    key: key.as_str(),
                    id: &id,
                    position,
                };
                save(conn, &place, &rows)
            }
            Job::Delete { key, id } => {
                let tx = begin(conn)?;
                for table in ["agent_session", "session_head"] {
                    delete_rows(&tx, table, key.as_str(), &id)?;
                }
                delete_parts(&tx, key.as_str(), &id)?;
                Ok(tx.commit()?)
            }
        });
        Done {
            id,
            deletion,
            result,
        }
    }

    fn connected<'a>(
        &self,
        conn: &'a mut Option<Connection>,
    ) -> Result<&'a mut Connection, StateError> {
        if conn.is_none() {
            let opened = self.database.connect()?;
            // A killed Coris loses nothing committed; a power cut may take
            // the newest saves (research R6).
            opened.pragma_update(None, "synchronous", "NORMAL")?;
            *conn = Some(opened);
        }
        Ok(conn.as_mut().expect("just opened"))
    }
}

struct Place<'a> {
    key: &'a str,
    id: &'a str,
    position: i64,
}

/// Takes the write lock at once: a transaction that starts by reading could
/// fail when another window wrote in between.
fn begin(conn: &mut Connection) -> rusqlite::Result<Transaction<'_>> {
    conn.transaction_with_behavior(TransactionBehavior::Immediate)
}

fn delete_rows(conn: &Connection, table: &str, key: &str, id: &str) -> rusqlite::Result<usize> {
    conn.execute(
        &format!("DELETE FROM {table} WHERE workspace_key = ?1 AND id = ?2"),
        params![key, id],
    )
}

fn delete_parts(conn: &Connection, key: &str, id: &str) -> rusqlite::Result<()> {
    delete_rows(conn, "session_entry", key, id)?;
    delete_rows(conn, "session_file", key, id)?;
    delete_rows(conn, "session_task", key, id)?;
    Ok(())
}

fn save(conn: &mut Connection, at: &Place, rows: &SessionRows) -> Result<(), StateError> {
    let stored: Option<(i64, String)> = conn
        .query_row(
            "SELECT position, json FROM session_head WHERE workspace_key = ?1 AND id = ?2",
            params![at.key, at.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match stored {
        None if rows.whole => save_first(conn, at, rows),
        None => Err(StateError::SessionMissing),
        Some((position, head))
            if !rows.whole
                && rows.entries.is_empty()
                && rows.files.is_empty()
                && rows.tasks.is_empty()
                && position == at.position
                && head == rows.head =>
        {
            Ok(())
        }
        Some(_) => {
            let tx = begin(conn)?;
            if rows.whole {
                delete_parts(&tx, at.key, at.id)?;
            }
            for (ix, json) in &rows.entries {
                put_entry(&tx, at, *ix, json)?;
            }
            for (turn, path, json) in &rows.files {
                put_file(&tx, at, *turn, path, json.as_deref())?;
            }
            put_tasks(&tx, at, rows)?;
            tx.execute(
                "DELETE FROM session_entry WHERE workspace_key = ?1 AND id = ?2 AND ix >= ?3",
                params![at.key, at.id, rows.len as i64],
            )?;
            let found = tx.execute(
                "UPDATE session_head SET position = ?3, json = ?4
                 WHERE workspace_key = ?1 AND id = ?2",
                params![at.key, at.id, at.position, rows.head],
            )?;
            if found == 0 {
                // Gone since it was read above; dropping `tx` undoes the rest.
                return Err(StateError::SessionMissing);
            }
            Ok(tx.commit()?)
        }
    }
}

/// The first save in parts. Until the head is there nobody reads the other
/// rows, so they go in several transactions; the last one writes the head
/// and removes the session's old form (research R7).
fn save_first(conn: &mut Connection, at: &Place, rows: &SessionRows) -> Result<(), StateError> {
    let mut tx = begin(conn)?;
    // Left by a save that did not reach its head.
    delete_parts(&tx, at.key, at.id)?;
    let mut size = 0;
    let entries = rows
        .entries
        .iter()
        .map(|(ix, json)| (json, Some(*ix), None));
    let files = rows
        .files
        .iter()
        .filter_map(|(turn, path, json)| Some((json.as_ref()?, None, Some((*turn, path)))));
    for (json, entry, file) in entries.chain(files) {
        if size > 0 && size + json.len() > BATCH_BYTES {
            tx.commit()?;
            tx = begin(conn)?;
            size = 0;
        }
        size += json.len();
        if let Some(ix) = entry {
            put_entry(&tx, at, ix, json)?;
        }
        if let Some((turn, path)) = file {
            put_file(&tx, at, turn, path, Some(json))?;
        }
    }
    if size > 0 {
        tx.commit()?;
        tx = begin(conn)?;
    }
    put_tasks(&tx, at, rows)?;
    tx.execute(
        "INSERT INTO session_head (workspace_key, id, position, json) VALUES (?1, ?2, ?3, ?4)",
        params![at.key, at.id, at.position, rows.head],
    )?;
    delete_rows(&tx, "agent_session", at.key, at.id)?;
    Ok(tx.commit()?)
}

fn put_entry(conn: &Connection, at: &Place, ix: usize, json: &str) -> rusqlite::Result<usize> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO session_entry (workspace_key, id, ix, json)
         VALUES (?1, ?2, ?3, ?4)",
    )?
    .execute(params![at.key, at.id, ix as i64, json])
}

fn put_file(
    conn: &Connection,
    at: &Place,
    turn: u32,
    path: &str,
    json: Option<&str>,
) -> rusqlite::Result<usize> {
    let Some(json) = json else {
        return conn.execute(
            "DELETE FROM session_file
             WHERE workspace_key = ?1 AND id = ?2 AND turn = ?3 AND path = ?4",
            params![at.key, at.id, turn, path],
        );
    };
    conn.prepare_cached(
        "INSERT OR REPLACE INTO session_file (workspace_key, id, turn, path, json)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![at.key, at.id, turn, path, json])
}

fn put_tasks(conn: &Connection, at: &Place, rows: &SessionRows) -> rusqlite::Result<()> {
    for (task, json) in &rows.tasks {
        match json {
            Some(json) => conn.execute(
                "INSERT OR REPLACE INTO session_task (workspace_key, id, task, json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![at.key, at.id, task, json],
            )?,
            None => conn.execute(
                "DELETE FROM session_task WHERE workspace_key = ?1 AND id = ?2 AND task = ?3",
                params![at.key, at.id, task],
            )?,
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::{StateStore, StoredSession};

    fn key(name: &str) -> WorkspaceKey {
        WorkspaceKey::folder(Path::new(&format!("/nowhere/{name}")))
    }

    fn rows(whole: bool, head: &str, len: usize, entries: &[(usize, &str)]) -> SessionRows {
        SessionRows {
            whole,
            head: head.into(),
            len,
            entries: entries.iter().map(|(i, j)| (*i, (*j).into())).collect(),
            files: vec![],
            tasks: vec![],
        }
    }

    fn write(writer: &SessionWriter, name: &str, position: i64, rows: SessionRows) -> Done {
        writer.push(Job::Save {
            key: key("w"),
            id: name.into(),
            position,
            rows: Box::new(move || Ok(rows)),
        });
        writer.run();
        writer.take_done().pop().unwrap()
    }

    fn save(writer: &SessionWriter, name: &str, position: i64, rows: SessionRows) {
        write(writer, name, position, rows).result.unwrap();
    }

    /// What is stored of `name`: its head and entries.
    fn stored(store: &StateStore, name: &str) -> Option<SessionRows> {
        let all = store.load_sessions(&key("w")).unwrap();
        all.into_iter().find_map(|s| match s {
            StoredSession::Parts { id, rows } if id == name => Some(rows),
            _ => None,
        })
    }

    fn texts(rows: &SessionRows) -> Vec<&str> {
        rows.entries.iter().map(|(_, j)| j.as_str()).collect()
    }

    fn count(store: &StateStore, table: &str) -> i64 {
        store
            .conn
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn a_session_is_saved_whole_then_in_parts() {
        let store = StateStore::in_memory();
        let writer = store.session_writer();
        let mut first = rows(true, "h1", 3, &[(0, "a"), (1, "b"), (2, "c")]);
        first.files = vec![
            (1, "/x".into(), Some("x1".into())),
            (2, "/x".into(), Some("x2".into())),
        ];
        first.tasks = vec![
            ("a".into(), Some("a1".into())),
            ("b".into(), Some("b1".into())),
        ];
        save(&writer, "s", 0, first);
        // One entry changed, one came, a file went and one changed.
        let mut next = rows(false, "h2", 4, &[(1, "B"), (3, "d")]);
        next.files = vec![(1, "/x".into(), None), (2, "/x".into(), Some("X2".into()))];
        next.tasks = vec![("a".into(), None), ("b".into(), Some("B".into()))];
        save(&writer, "s", 0, next);
        let now = stored(&store, "s").unwrap();
        assert_eq!((now.head.as_str(), now.len), ("h2", 4));
        assert_eq!(texts(&now), ["a", "B", "c", "d"]);
        assert_eq!(now.files, [(2, "/x".to_owned(), Some("X2".to_owned()))]);
        assert_eq!(now.tasks, [("b".to_owned(), Some("B".to_owned()))]);
        // A task alone is written too.
        let mut task = rows(false, "h2", 4, &[]);
        task.tasks = vec![("c".into(), Some("c1".into()))];
        save(&writer, "s", 0, task);
        assert_eq!(stored(&store, "s").unwrap().tasks.len(), 2);
        // Cut to two, then a new third.
        save(&writer, "s", 0, rows(false, "h3", 2, &[]));
        assert_eq!(texts(&stored(&store, "s").unwrap()), ["a", "B"]);
        save(&writer, "s", 0, rows(false, "h4", 3, &[(2, "new")]));
        assert_eq!(texts(&stored(&store, "s").unwrap()), ["a", "B", "new"]);
    }

    #[test]
    fn an_unchanged_head_without_parts_writes_nothing_and_a_new_position_does() {
        let store = StateStore::in_memory();
        let writer = store.session_writer();
        save(&writer, "s", 0, rows(true, "h", 1, &[(0, "a")]));
        let changes = |w: &SessionWriter| lock(&w.conn).as_ref().unwrap().total_changes();
        let before = changes(&writer);
        save(&writer, "s", 0, rows(false, "h", 1, &[]));
        assert_eq!(changes(&writer), before);
        save(&writer, "s", 2, rows(false, "h", 1, &[]));
        assert_eq!(changes(&writer), before + 1);
    }

    #[test]
    fn parts_of_a_session_that_is_not_stored_are_refused() {
        let store = StateStore::in_memory();
        let writer = store.session_writer();
        let done = write(&writer, "s", 0, rows(false, "h", 2, &[(1, "b")]));
        assert!(matches!(done.result, Err(StateError::SessionMissing)));
        assert!(store.load_sessions(&key("w")).unwrap().is_empty());
        assert_eq!(count(&store, "session_entry"), 0);
    }

    #[test]
    fn the_old_form_goes_with_the_first_head_and_not_before() {
        let store = StateStore::in_memory();
        let writer = store.session_writer();
        store
            .conn
            .execute(
                "INSERT INTO agent_session VALUES (?1, 's', 0, 'old')",
                params![key("w").as_str()],
            )
            .unwrap();
        // A first save that stopped before its head.
        store
            .conn
            .execute(
                "INSERT INTO session_entry VALUES (?1, 's', 7, 'stray')",
                params![key("w").as_str()],
            )
            .unwrap();
        assert_eq!(
            store.load_sessions(&key("w")).unwrap(),
            [StoredSession::Old {
                id: "s".into(),
                json: "old".into()
            }]
        );
        save(&writer, "s", 0, rows(true, "h", 9, &[(0, "a")]));
        assert_eq!(texts(&stored(&store, "s").unwrap()), ["a"], "no stray row");
        assert_eq!(count(&store, "agent_session"), 0);
        assert_eq!(store.load_sessions(&key("w")).unwrap().len(), 1);
    }

    #[test]
    fn jobs_are_written_in_order_and_one_failure_stops_no_other() {
        let store = StateStore::in_memory();
        let writer = store.session_writer();
        let push = |id: &str, rows: Result<SessionRows, String>| {
            writer.push(Job::Save {
                key: key("w"),
                id: id.into(),
                position: 0,
                rows: Box::new(move || rows),
            })
        };
        push("a", Ok(rows(true, "h", 0, &[])));
        push("bad", Err("not text".into()));
        writer.push(Job::Delete {
            key: key("w"),
            id: "a".into(),
        });
        push("b", Ok(rows(true, "h", 0, &[])));
        writer.run();
        let done = writer.take_done();
        let ended: Vec<_> = done
            .iter()
            .map(|d| (d.id.as_str(), d.deletion, d.result.is_ok()))
            .collect();
        assert_eq!(
            ended,
            [
                ("a", false, true),
                ("bad", false, false),
                ("a", true, true),
                ("b", false, true)
            ]
        );
        assert!(done[1].result.as_ref().unwrap_err().to_string() == "not text");
        assert!(stored(&store, "a").is_none() && stored(&store, "b").is_some());
        assert!(writer.take_done().is_empty());
    }

    #[test]
    fn run_waits_for_the_jobs_another_thread_took() {
        let store = StateStore::in_memory();
        let writer = Arc::new(store.session_writer());
        let (started, starts) = channel();
        writer.push(Job::Save {
            key: key("w"),
            id: "s".into(),
            position: 0,
            rows: Box::new(move || {
                started.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(100));
                Ok(rows(true, "h", 0, &[]))
            }),
        });
        let other = writer.clone();
        let thread = std::thread::spawn(move || other.run());
        starts.recv().unwrap();
        // A push does not wait; the run does, and deletes after the save.
        let begun = Instant::now();
        writer.push(Job::Delete {
            key: key("w"),
            id: "s".into(),
        });
        assert!(begun.elapsed() < Duration::from_millis(50));
        writer.run();
        assert_eq!(writer.take_done().len(), 2);
        assert!(stored(&store, "s").is_none());
        thread.join().unwrap();
    }

    #[test]
    fn two_windows_save_at_once_and_other_state_waits_for_a_batch_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let store = StateStore::open(dir.path()).unwrap();
        let big = "x".repeat(20_000);
        let threads: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|id| {
                let writer = store.session_writer();
                let big = big.clone();
                std::thread::spawn(move || {
                    let entries: Vec<_> = (0..500).map(|i| (i, big.as_str())).collect();
                    save(&writer, id, 0, rows(true, "h", 500, &entries));
                    for i in 0..50 {
                        let head = format!("h{i}");
                        save(&writer, id, 0, rows(false, &head, 500, &[(499, &big)]));
                    }
                })
            })
            .collect();
        while threads.iter().any(|t| !t.is_finished()) {
            store.set_trusted(Path::new("/nowhere/t"), true).unwrap();
            store.load_sessions(&key("other")).unwrap();
        }
        for thread in threads {
            thread.join().unwrap();
        }
        for id in ["a", "b"] {
            let s = stored(&store, id).unwrap();
            assert_eq!((s.head.as_str(), s.entries.len()), ("h49", 500));
        }
    }

    #[test]
    fn a_newer_database_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = StateStore::open(dir.path()).unwrap();
            save(&store.session_writer(), "s", 0, rows(true, "h", 0, &[]));
            store.conn.pragma_update(None, "user_version", 99).unwrap();
        }
        let store = StateStore::open(dir.path()).unwrap();
        assert!(store.is_read_only());
        let done = write(&store.session_writer(), "s", 0, rows(false, "h2", 0, &[]));
        assert!(done.result.is_err());
        assert_eq!(stored(&store, "s").unwrap().head, "h");
    }
}
