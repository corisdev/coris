//! Watching the directories the Files tab shows.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{EventKind, PathOp, RecommendedWatcher, RecursiveMode, Watcher as _};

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
    known: Known,
    /// Whole folders have a watcher of their own: here macOS follows all
    /// that is in them.
    trees: Option<Trees>,
    tx: Sender<Message>,
}

type Known = Arc<Mutex<HashMap<PathBuf, PathBuf>>>;

struct Trees {
    inner: RecommendedWatcher,
    known: Known,
    /// The directories followed in each folder.
    dirs: HashMap<PathBuf, HashSet<PathBuf>>,
}

/// A watcher that tells `tx` of changes in the directories of `known`.
fn platform(tx: Sender<Message>, known: Known) -> Result<RecommendedWatcher, ProjectError> {
    notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        let message = match result {
            Ok(event) => {
                if matches!(event.kind, EventKind::Access(_)) {
                    return;
                }
                if event.need_rescan() {
                    Message::Lost("events were lost".into())
                } else {
                    let map = known.lock().expect("watch map lock");
                    let dirs: Vec<_> = event
                        .paths
                        .iter()
                        .filter_map(|p| p.parent())
                        .filter_map(|p| map.get(p).cloned())
                        .collect();
                    if dirs.is_empty() {
                        return;
                    }
                    Message::Dirs(dirs)
                }
            }
            Err(e) => Message::Lost(e.to_string()),
        };
        let _ = tx.send(message);
    })
    .map_err(|e| ProjectError::Watch(e.to_string()))
}

impl Watcher {
    /// `on_event` runs on a background thread.
    pub fn new(on_event: impl Fn(FsEvent) + Send + 'static) -> Result<Self, ProjectError> {
        let known = Known::default();
        let (tx, rx) = channel::<Message>();
        std::thread::spawn(move || coalesce(rx, on_event));
        Ok(Self {
            inner: platform(tx.clone(), known.clone())?,
            counts: HashMap::new(),
            known,
            trees: None,
            tx,
        })
    }

    /// Reports changes to the children of `dirs`, all in `root`, and of no
    /// other directory. Called again, it follows the new list.
    ///
    /// macOS allows few watched paths and follows a whole folder at the cost
    /// of one; elsewhere that would add every directory in `target/`, so each
    /// one of `dirs` is watched.
    pub fn watch_tree(&mut self, root: &Path, dirs: &[PathBuf]) -> Result<(), ProjectError> {
        if self.trees.is_none() {
            let known = Known::default();
            self.trees = Some(Trees {
                inner: platform(self.tx.clone(), known.clone())?,
                known,
                dirs: HashMap::new(),
            });
        }
        match &mut self.trees {
            Some(trees) => trees.follow(root, dirs.iter().cloned().collect()),
            None => Ok(()),
        }
    }

    /// Stops [`Self::watch_tree`] for `root`.
    pub fn unwatch_tree(&mut self, root: &Path) {
        if let Some(trees) = &mut self.trees {
            let _ = trees.follow(root, HashSet::new());
            trees.dirs.remove(root);
        }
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

impl Trees {
    fn follow(&mut self, root: &Path, dirs: HashSet<PathBuf>) -> Result<(), ProjectError> {
        let recursive = cfg!(target_os = "macos");
        let before = self.dirs.insert(root.to_path_buf(), dirs.clone());
        let new_root = before.is_none();
        let before = before.unwrap_or_default();
        {
            let mut known = self.known.lock().expect("watch map lock");
            known.retain(|_, dir| !before.contains(dir) || dirs.contains(dir));
            let real = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
            for dir in &dirs {
                known.insert(dir.clone(), dir.clone());
                if let Ok(inside) = dir.strip_prefix(root)
                    && real != root
                {
                    known.insert(real.join(inside), dir.clone());
                }
            }
        }
        if recursive {
            if dirs.is_empty() {
                let _ = self.inner.unwatch(root);
                return Ok(());
            }
            if !new_root && !before.is_empty() {
                return Ok(());
            }
            let watched = self.inner.watch(root, RecursiveMode::Recursive);
            return watched.map_err(|e| {
                self.dirs.remove(root);
                ProjectError::Watch(e.to_string())
            });
        }
        for gone in before.difference(&dirs) {
            // It may be gone from the disk too.
            let _ = self.inner.unwatch(gone);
        }
        let mut todo: Vec<PathOp> = (dirs.difference(&before))
            .map(PathOp::watch_non_recursive)
            .collect();
        while !todo.is_empty() {
            let Err(e) = self.inner.update_paths(todo) else {
                break;
            };
            // One that went since it was listed is no reason to stop.
            let went = (e.origin.as_ref()).is_some_and(|op| !op.as_path().exists());
            if !went {
                return Err(ProjectError::Watch(e.source.to_string()));
            }
            todo = e.remaining;
        }
        Ok(())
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

    #[test]
    fn a_tree_reports_its_directories_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        let (src, deep, target) = (root.join("src"), root.join("src/deep"), root.join("target"));
        for dir in [&deep, &target] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let (mut w, rx) = watcher();
        w.watch_dir(&root).unwrap();
        let mut dirs = vec![root.clone(), src.clone(), deep.clone()];
        w.watch_tree(&root, &dirs).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        drain(&rx);

        std::fs::write(deep.join("a.rs"), "").unwrap();
        expect_dir(&rx, &deep);
        drain(&rx);
        std::fs::create_dir(target.join("debug")).unwrap();
        std::fs::write(target.join("debug/out"), "").unwrap();
        let built = drain(&rx);
        for dir in [&target, &target.join("debug")] {
            assert!(!built.contains(&FsEvent::DirChanged(dir.clone())));
        }

        // A new directory is a change of the one it is in, and then joins.
        let new = src.join("new");
        std::fs::create_dir(&new).unwrap();
        expect_dir(&rx, &src);
        dirs.push(new.clone());
        w.watch_tree(&root, &dirs).unwrap();
        drain(&rx);
        std::fs::write(new.join("b.rs"), "").unwrap();
        expect_dir(&rx, &new);

        // Whoever watches a directory for itself goes on.
        w.unwatch_tree(&root);
        drain(&rx);
        std::fs::write(deep.join("c.rs"), "").unwrap();
        std::fs::write(root.join("d.rs"), "").unwrap();
        let left = drain(&rx);
        assert!(!left.contains(&FsEvent::DirChanged(deep)));
        assert!(left.contains(&FsEvent::DirChanged(root)));
    }
}
