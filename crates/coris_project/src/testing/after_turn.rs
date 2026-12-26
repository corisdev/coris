//! Tests that run by themselves after a turn of an agent
//! (`specs/082-tests-after-turn`): which of them, and which run is next.
//! Nothing here starts a program.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::{FolderTests, Package, Pick, Tool, commands};

/// What the user chose for a folder. Kept beside its trust, never in a
/// settings layer (FR-002).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Off,
    ChangedPackages,
    AllTests,
}

impl Choice {
    pub const ALL: [Self; 3] = [Self::Off, Self::ChangedPackages, Self::AllTests];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::ChangedPackages => "Changed Packages",
            Self::AllTests => "All Tests",
        }
    }

    /// As it is saved; none when it is off.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::ChangedPackages => Some("changed"),
            Self::AllTests => Some("all"),
        }
    }

    pub fn from_key(key: &str) -> Self {
        let of = |choice: &Self| choice.key() == Some(key);
        Self::ALL.into_iter().find(of).unwrap_or_default()
    }
}

/// How a folder was when the first turn since the last finished run began.
#[derive(Debug, Clone)]
pub struct Base {
    at: SystemTime,
    /// None until it is read.
    folder: Option<Arc<FolderTests>>,
}

impl Base {
    /// The files that changed until `now`, however they were changed
    /// (FR-004). What was written since the turn began counts by its time:
    /// the agent may have been faster than the reading.
    pub fn changed(&self, now: &FolderTests) -> Vec<PathBuf> {
        let mut changed: BTreeSet<PathBuf> = (now.files.iter())
            .filter(|(_, stamp)| stamp.0.is_some_and(|written| written >= self.at))
            .map(|(file, _)| now.root.join(file))
            .collect();
        if let Some(before) = &self.folder {
            changed.extend(now.changed_since(before).into_iter().map(|(file, _)| file));
        }
        changed.into_iter().collect()
    }
}

fn has_tests(package: &Package) -> bool {
    package.targets.iter().any(|t| !t.items.is_empty())
}

fn pick_of(folder: &FolderTests, package: &Package) -> Pick {
    let dir = package.dir.strip_prefix(&folder.root);
    let dir = dir.unwrap_or(&package.dir);
    Pick::Package(folder.root.as_path().into(), dir.into(), package.tool)
}

/// What to run once the files `changed` did. Nothing when none of them is in
/// a package with tests.
pub fn picks_after(folder: &FolderTests, changed: &[PathBuf], choice: Choice) -> Vec<Pick> {
    // The innermost package has a file; a directory may be two packages.
    let dirs: BTreeSet<&Path> = (changed.iter())
        .filter_map(|file| {
            (folder.packages.iter())
                .map(|p| p.dir.as_path())
                .filter(|dir| file.starts_with(dir))
                .max_by_key(|dir| dir.components().count())
        })
        .collect();
    let picks: Vec<Pick> = (folder.packages.iter())
        .filter(|p| dirs.contains(p.dir.as_path()) && has_tests(p))
        .map(|p| pick_of(folder, p))
        .collect();
    match choice {
        Choice::Off => Vec::new(),
        Choice::ChangedPackages => picks,
        Choice::AllTests if picks.is_empty() => picks,
        Choice::AllTests => vec![Pick::Folder(folder.root.as_path().into())],
    }
}

/// The names of the packages in `picks`, each once.
pub fn package_names(folder: &FolderTests, picks: &[Pick]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for package in &folder.packages {
        if picks.contains(&pick_of(folder, package)) && !names.contains(&package.name) {
            names.push(package.name.clone());
        }
    }
    names
}

/// The commands that `choice` runs, for the question before it is turned on.
pub fn commands_after(folder: &FolderTests, choice: Choice, reporters: &Path) -> Vec<String> {
    let shown = |pick: Pick| {
        let (commands, _) = commands(folder, &[pick], reporters);
        commands.into_iter().map(|c| c.shown)
    };
    match choice {
        Choice::Off => Vec::new(),
        Choice::AllTests => shown(Pick::Folder(folder.root.as_path().into())).collect(),
        Choice::ChangedPackages => {
            let mut of: BTreeMap<Tool, Vec<&Package>> = BTreeMap::new();
            for package in folder.packages.iter().filter(|p| has_tests(p)) {
                of.entry(package.tool).or_default().push(package);
            }
            (of.into_iter())
                .flat_map(|(tool, packages)| match (&packages[..], tool) {
                    ([one], _) => shown(pick_of(folder, one)).collect(),
                    (_, Tool::Cargo) => vec!["cargo test -p <changed packages>".into()],
                    (_, Tool::Vitest) => vec!["vitest run <changed packages>".into()],
                    (_, Tool::Jest) => vec!["jest <changed packages>".into()],
                })
                .collect()
        }
    }
}

/// A turn whose tests are to run, and the line that tells of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub session: String,
    pub line: u64,
}

/// What a turn that starts means for the tests.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Started {
    /// The folder is to be listed: [`Turns::base_read`] takes it.
    pub read: bool,
    /// Their tests do not run any more, or are to be stopped.
    pub dropped: Vec<Due>,
    /// The run that goes on in the working copy is to be stopped.
    pub stop: bool,
}

/// A run to start.
#[derive(Debug, PartialEq, Eq)]
pub struct Next {
    pub root: PathBuf,
    pub turns: Vec<Due>,
    pub picks: Vec<Pick>,
}

/// What a line waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitsFor {
    Run,
    Turn,
}

/// A run that goes on.
#[derive(Debug)]
struct Going {
    root: PathBuf,
    turns: Vec<Due>,
    /// "Run Now" started it: others do not wait for it.
    now: bool,
    /// A new turn stopped it.
    dropped: bool,
}

/// One working copy.
#[derive(Debug, Default)]
struct Place {
    base: Option<Base>,
    /// The sessions in a turn, with the turn.
    busy: HashMap<String, u32>,
    due: Vec<Due>,
    picks: Vec<Pick>,
}

/// The turns of all sessions of Coris, as far as their tests go.
#[derive(Debug, Default)]
pub struct Turns {
    places: HashMap<PathBuf, Place>,
    /// Working copies with turns that are due, in the order they ended.
    order: Vec<PathBuf>,
    going: Vec<Going>,
}

impl Turns {
    /// A turn of `session` starts in the working copy `root`: files change
    /// from now on, so a run there would say nothing.
    pub fn start_turn(&mut self, root: &Path, session: &str, turn: u32, at: SystemTime) -> Started {
        let place = self.places.entry(root.to_path_buf()).or_default();
        place.busy.insert(session.to_owned(), turn);
        let read = place.base.is_none();
        place.base.get_or_insert(Base { at, folder: None });
        let mut dropped = std::mem::take(&mut place.due);
        self.order.retain(|r| r != root);
        let going = self.going.iter_mut().find(|g| g.root == *root);
        let stop = going.is_some_and(|going| {
            dropped.append(&mut going.turns);
            !std::mem::replace(&mut going.dropped, true)
        });
        Started {
            read,
            dropped,
            stop,
        }
    }

    /// The listing that [`start_turn`](Self::start_turn) asked for.
    pub fn base_read(&mut self, root: &Path, folder: Arc<FolderTests>) {
        if let Some(base) = self.places.get_mut(root).and_then(|p| p.base.as_mut()) {
            base.folder.get_or_insert(folder);
        }
    }

    pub fn base(&self, root: &Path) -> Option<Base> {
        self.places.get(root)?.base.clone()
    }

    /// Whether `turn` is still the last of its session.
    pub fn is_last(&self, root: &Path, session: &str, turn: u32) -> bool {
        let place = self.places.get(root);
        place.and_then(|p| p.busy.get(session)) == Some(&turn)
    }

    /// The turn ended and `picks` changed. `normal`: its tests are to run.
    /// Whether they wait now.
    pub fn end_turn(
        &mut self,
        root: &Path,
        of: Due,
        turn: u32,
        normal: bool,
        picks: Vec<Pick>,
    ) -> bool {
        if !self.is_last(root, &of.session, turn) {
            return false;
        }
        let Some(place) = self.places.get_mut(root) else {
            return false;
        };
        place.busy.remove(&of.session);
        if picks.is_empty() {
            // Others that wait there keep what they wait for.
            self.tidy(root);
            return false;
        }
        place.picks = picks;
        if normal {
            place.due.push(of);
            if !self.order.iter().any(|r| r == root) {
                self.order.push(root.to_path_buf());
            }
        }
        normal
    }

    /// Forgets the base once nobody needs it, and a place without anything.
    fn tidy(&mut self, root: &Path) {
        let Some(place) = self.places.get_mut(root) else {
            return;
        };
        if place.due.is_empty() {
            self.order.retain(|r| r != root);
            if place.busy.is_empty() {
                self.places.remove(root);
            }
        }
    }

    /// The session is closed, or its agent is gone. The working copies whose
    /// run is to be stopped: it went on for this session alone.
    pub fn end_session(&mut self, session: &str) -> Vec<PathBuf> {
        for root in self.places.keys().cloned().collect::<Vec<_>>() {
            if let Some(place) = self.places.get_mut(&root) {
                place.busy.remove(session);
                place.due.retain(|due| due.session != session);
                self.tidy(&root);
            }
        }
        let mut stop = Vec::new();
        for going in &mut self.going {
            let had = !going.turns.is_empty();
            going.turns.retain(|due| due.session != session);
            if had && going.turns.is_empty() && !going.dropped {
                stop.push(going.root.clone());
            }
        }
        stop
    }

    /// The run to start, if one may: at most one goes on that no "Run Now"
    /// started. `taken`: the user's own run goes on in a working copy.
    pub fn next(&mut self, taken: impl Fn(&Path) -> bool) -> Option<Next> {
        if self.going.iter().any(|g| !g.now) {
            return None;
        }
        let free = |root: &&PathBuf| {
            let place = self.places.get(*root);
            place.is_some_and(|p| p.busy.is_empty())
                && !taken(root)
                && !self.going.iter().any(|g| g.root == **root)
        };
        let root = self.order.iter().find(free)?.clone();
        self.begin(&root, false)
    }

    /// "Run Now" on a line that waits. None while tests go on there.
    pub fn run_now(&mut self, line: u64) -> Option<Next> {
        let root = self.root_of(line)?;
        if self.going.iter().any(|g| g.root == root) {
            return None;
        }
        self.begin(&root, true)
    }

    fn begin(&mut self, root: &Path, now: bool) -> Option<Next> {
        let place = self.places.get_mut(root)?;
        let turns = std::mem::take(&mut place.due);
        self.order.retain(|r| r != root);
        self.going.push(Going {
            root: root.to_path_buf(),
            turns: turns.clone(),
            now,
            dropped: false,
        });
        Some(Next {
            root: root.to_path_buf(),
            turns,
            picks: place.picks.clone(),
        })
    }

    fn root_of(&self, line: u64) -> Option<PathBuf> {
        let of = |place: &Place| place.due.iter().any(|due| due.line == line);
        let found = self.places.iter().find(|(_, place)| of(place))?;
        Some(found.0.clone())
    }

    /// "Cancel" on a line that waits.
    pub fn cancel(&mut self, line: u64) {
        if let Some(root) = self.root_of(line)
            && let Some(place) = self.places.get_mut(&root)
        {
            place.due.retain(|due| due.line != line);
            self.tidy(&root);
        }
    }

    /// It was turned on or off in `root`: what was before does not count.
    /// The turns that waited.
    pub fn forget(&mut self, root: &Path) -> Vec<Due> {
        self.order.retain(|r| r != root);
        let place = self.places.remove(root);
        place.map(|place| place.due).unwrap_or_default()
    }

    /// Every session with a turn that goes on, waits or is tested.
    pub fn sessions(&self) -> BTreeSet<String> {
        let of_places = self.places.values().flat_map(|place| {
            let due = place.due.iter().map(|due| &due.session);
            place.busy.keys().chain(due)
        });
        let of_runs = self.going.iter().flat_map(|g| &g.turns);
        let of_runs = of_runs.map(|due| &due.session);
        of_places.chain(of_runs).cloned().collect()
    }

    /// The run in `root` is over, however it ended. The turns it was for.
    /// After a new turn stopped it, what had changed is still to be tested.
    pub fn run_over(&mut self, root: &Path) -> Vec<Due> {
        let Some(at) = self.going.iter().position(|g| g.root == *root) else {
            return Vec::new();
        };
        let going = self.going.remove(at);
        if !going.dropped {
            self.tidy(root);
        }
        going.turns
    }

    /// The working copies whose tests wait, the first in order first.
    pub fn order(&self) -> &[PathBuf] {
        &self.order
    }

    /// Every line that waits, and for what.
    pub fn waiting(&self) -> Vec<(Due, WaitsFor)> {
        let of = |root: &PathBuf| {
            let place = &self.places[root];
            let waits = match place.busy.is_empty() {
                true => WaitsFor::Run,
                false => WaitsFor::Turn,
            };
            place.due.iter().map(move |due| (due.clone(), waits))
        };
        self.order.iter().flat_map(of).collect()
    }
}

#[cfg(test)]
mod tests;
