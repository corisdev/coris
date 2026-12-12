//! Watching the directories the Files tab shows.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::{FsEvent, ProjectError};

/// Changes to one directory are reported at most once per this long.
const COALESCE: Duration = Duration::from_millis(100);

/// Reports changes to the children of the directories it is asked to watch.
///
/// Each directory is watched on its own, not recursively, so a build writing
/// thousands of files under `target/` costs nothing while `target/` is
/// collapsed. A directory can be watched by several callers: it stays
/// watched until each has released it.
pub struct Watcher {
    inner: RecommendedWatcher,
    counts: HashMap<PathBuf, usize>,
    /// Watched directories by the path the platform reports them under
    /// (macOS reports `/private/var/...` for `/var/...`) and as given.
    known: Arc<Mutex<HashMap<PathBuf, PathBuf>>>,
}

impl Watcher {
    /// `on_event` runs on a background thread.
    pub fn new(on_event: impl Fn(FsEvent) + Send + 'static) -> Result<Self, ProjectError> {
        let known: Arc<Mutex<HashMap<PathBuf, PathBuf>>> = Arc::default();
        let (tx, rx) = channel::<Message>();
        std::thread::spawn(move || coalesce(rx, on_event));
        let map = known.clone();
        let inner = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
            let message = match result {
                Ok(event) => {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    if event.need_rescan() {
                        Message::Lost("events were lost".into())
                    } else {
                        let map = map.lock().expect("watch map lock");
                        let dirs = event
                            .paths
                            .iter()
                            .filter_map(|p| p.parent())
                            .filter_map(|p| map.get(p).cloned())
                            .collect();
                        Message::Dirs(dirs)
                    }
                }
                Err(e) => Message::Lost(e.to_string()),
            };
            let _ = tx.send(message);
        })
        .map_err(|e| ProjectError::Watch(e.to_string()))?;
        Ok(Self {
            inner,
            counts: HashMap::new(),
            known,
        })
    }

    /// Starts reporting changes to the children of `abs_dir`.
    pub fn watch_dir(&mut self, abs_dir: &Path) -> Result<(), ProjectError> {
        let count = self.counts.entry(abs_dir.to_path_buf()).or_insert(0);
        if *count == 0 {
            self.inner
                .watch(abs_dir, RecursiveMode::NonRecursive)
                .map_err(|e| {
                    self.counts.remove(abs_dir);
                    ProjectError::Watch(e.to_string())
                })?;
            let mut known = self.known.lock().expect("watch map lock");
            known.insert(abs_dir.to_path_buf(), abs_dir.to_path_buf());
            if let Ok(canonical) = std::fs::canonicalize(abs_dir) {
                known.insert(canonical, abs_dir.to_path_buf());
            }
        }
        if let Some(count) = self.counts.get_mut(abs_dir) {
            *count += 1;
        }
        Ok(())
    }

    /// Releases one `watch_dir` of `abs_dir`; the last release stops the watch.
    pub fn unwatch_dir(&mut self, abs_dir: &Path) {
        let Some(count) = self.counts.get_mut(abs_dir) else {
            return;
        };
        *count -= 1;
        if *count > 0 {
            return;
        }
        self.counts.remove(abs_dir);
        let _ = self.inner.unwatch(abs_dir);
        self.known
            .lock()
            .expect("watch map lock")
            .retain(|_, original| original != abs_dir);
    }
}

enum Message {
    Dirs(Vec<PathBuf>),
    Lost(String),
}

/// Collects what arrives within [`COALESCE`] of the first message and reports
/// each directory once.
fn coalesce(rx: Receiver<Message>, on_event: impl Fn(FsEvent)) {
    while let Ok(first) = rx.recv() {
        let mut dirs = HashSet::new();
        let mut lost = None;
        let mut take = |message: Message| match message {
            Message::Dirs(d) => dirs.extend(d),
            Message::Lost(reason) => lost = Some(reason),
        };
        take(first);
        let deadline = Instant::now() + COALESCE;
        loop {
            let wait = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(message) => take(message),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if let Some(reason) = lost {
            on_event(FsEvent::Error(reason));
        }
        for dir in dirs {
            on_event(FsEvent::DirChanged(dir));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn watcher() -> (Watcher, mpsc::Receiver<FsEvent>) {
        let (tx, rx) = mpsc::channel();
        let watcher = Watcher::new(move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        (watcher, rx)
    }

    const WAIT: Duration = Duration::from_secs(2);

    fn expect_dir(rx: &mpsc::Receiver<FsEvent>, dir: &Path) {
        let start = Instant::now();
        loop {
            match rx.recv_timeout(WAIT.saturating_sub(start.elapsed())) {
                Ok(FsEvent::DirChanged(d)) if d == dir => return,
                Ok(_) => {}
                Err(_) => panic!("no change reported for {}", dir.display()),
            }
        }
    }

    fn drain(rx: &mpsc::Receiver<FsEvent>) -> Vec<FsEvent> {
        std::thread::sleep(Duration::from_millis(600));
        rx.try_iter().collect()
    }

    #[test]
    fn creating_renaming_and_deleting_report_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let (mut w, rx) = watcher();
        w.watch_dir(dir.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));

        let a = dir.path().join("a.txt");
        std::fs::write(&a, "x").unwrap();
        expect_dir(&rx, dir.path());
        drain(&rx);

        std::fs::rename(&a, dir.path().join("b.txt")).unwrap();
        expect_dir(&rx, dir.path());
        drain(&rx);

        std::fs::remove_file(dir.path().join("b.txt")).unwrap();
        expect_dir(&rx, dir.path());
    }

    #[test]
    fn a_burst_is_reported_a_few_times_not_once_per_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut w, rx) = watcher();
        w.watch_dir(dir.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        for i in 0..1000 {
            std::fs::write(dir.path().join(format!("f{i}")), "").unwrap();
        }
        expect_dir(&rx, dir.path());
        let reports = 1 + drain(&rx).len();
        assert!(reports < 50, "{reports} reports for 1000 files");
    }

    #[test]
    fn changes_below_a_watched_directory_are_not_reported() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        let (mut w, rx) = watcher();
        w.watch_dir(dir.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(dir.path().join("sub/deep.txt"), "").unwrap();
        let sub = dir.path().join("sub");
        assert!(
            drain(&rx)
                .iter()
                .all(|e| *e != FsEvent::DirChanged(sub.clone())),
            "sub is not watched"
        );
    }

    #[test]
    fn unwatching_stops_reports_after_the_last_release() {
        let dir = tempfile::tempdir().unwrap();
        let (mut w, rx) = watcher();
        // Two nested roots may watch the same directory.
        w.watch_dir(dir.path()).unwrap();
        w.watch_dir(dir.path()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        w.unwatch_dir(dir.path());
        std::fs::write(dir.path().join("one"), "").unwrap();
        expect_dir(&rx, dir.path());
        drain(&rx);
        w.unwatch_dir(dir.path());
        std::fs::write(dir.path().join("two"), "").unwrap();
        assert!(drain(&rx).is_empty());
    }
}
