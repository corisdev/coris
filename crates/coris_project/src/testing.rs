//! The tests of a folder (`specs/077-test-explorer`): found by reading its
//! files, run by its own tool, and what became of them. Listing never starts
//! a program (constitution III); [`commands`] only says what to start.

mod after_turn;
mod command;
mod read;
mod results;
mod rust;
mod script;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub use after_turn::{
    Base, Choice, Due, Next, Started, Turns, WaitsFor, commands_after, package_names, picks_after,
};
pub use command::{CannotRun, TestCommand, commands, write_reporters};
pub use read::{Event, Failure, Place, Reader};
pub use results::{
    Counts, Filter, Look, Results, RowKind, RunEnd, State, TestResult, TestRow, TestRun, TestRunId,
    rows,
};

/// Files are parsed on this many threads.
const THREADS: usize = 4;

/// Between the names of groups and test, where they are shown as one.
const BETWEEN: &str = " \u{203a} ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    Cargo,
    Vitest,
    Jest,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cargo => "cargo test",
            Self::Vitest => "Vitest",
            Self::Jest => "Jest",
        }
    }
}

/// A program or a file the tool runs on its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TargetKind {
    Lib,
    Bin(String),
    Test(String),
    /// A test file of Vitest or Jest, relative to the folder.
    File(PathBuf),
}

/// Names a test or a group across listings.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TestId {
    /// The folder or worktree.
    pub root: Arc<Path>,
    /// The package's directory, relative to `root`: two packages may share a
    /// name.
    pub package: Arc<Path>,
    pub target: TargetKind,
    /// From the outermost group to the test; empty for the target itself.
    pub path: Vec<String>,
}

impl TestId {
    /// The same target with another path.
    fn with(&self, path: Vec<String>) -> Self {
        Self {
            path,
            ..self.clone()
        }
    }

    /// Whether it is of the target `target`.
    fn is_in(&self, target: &Self) -> bool {
        self.target == target.target && self.package == target.package && self.root == target.root
    }

    /// The full name, as the tool prints it.
    pub fn name(&self) -> String {
        match self.target {
            TargetKind::File(_) => self.path.join(BETWEEN),
            _ => self.path.join("::"),
        }
    }
}

/// What the user asks to run: all of a folder, of a package, or an item.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Pick {
    Folder(Arc<Path>),
    /// With its tool: a directory may be a Cargo and an npm package.
    Package(Arc<Path>, Arc<Path>, Tool),
    Item(TestId),
}

impl Pick {
    pub fn root(&self) -> &Arc<Path> {
        match self {
            Self::Folder(root) | Self::Package(root, ..) => root,
            Self::Item(id) => &id.root,
        }
    }

    /// Whether a test, or a target, is in what was picked.
    pub fn holds(&self, id: &TestId) -> bool {
        match self {
            Self::Folder(root) => *root == id.root,
            Self::Package(root, package, tool) => {
                let script = matches!(id.target, TargetKind::File(_));
                *root == id.root && *package == id.package && script == (*tool != Tool::Cargo)
            }
            Self::Item(item) => id.is_in(item) && id.path.starts_with(&item.path),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemKind {
    /// A module in a file of its own: it has no line that a mark could be on.
    Module,
    /// A module or a `describe` written in the file.
    Group,
    Test,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub kind: ItemKind,
    pub file: Arc<Path>,
    /// The line that names it (`fn`, `mod`, `it(`), and the last, from 1.
    pub line: u32,
    pub end_line: u32,
    /// `#[ignore]`, `.skip`, `.todo`.
    pub skipped: bool,
    /// Its real names are made while running, and match this.
    pub pattern: Option<String>,
    pub children: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    /// The file it starts from.
    pub file: Arc<Path>,
    /// The name of the program Cargo builds from it.
    program: String,
    /// `required-features`.
    pub features: Vec<String>,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub dir: PathBuf,
    pub tool: Tool,
    /// Where its tool runs.
    pub run_dir: PathBuf,
    /// The directory the tool's paths start from: the Cargo workspace, which
    /// may be above the folder.
    pub base: PathBuf,
    pub targets: Vec<Target>,
}

/// When a file was written, and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp(Option<SystemTime>, u64);

/// A test or group as one file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Raw {
    name: String,
    kind: RawKind,
    line: u32,
    end_line: u32,
    skipped: bool,
    pattern: Option<String>,
    children: Vec<Raw>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RawKind {
    Test,
    Group,
    /// `mod x;`, with the path of its attribute.
    File(Option<String>),
}

type Parsed = Arc<Vec<Raw>>;

/// What of a target a file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    package: usize,
    target: usize,
    path: Vec<String>,
}

/// The tests of one folder or worktree.
#[derive(Debug, Clone, Default)]
pub struct FolderTests {
    pub root: PathBuf,
    pub language: Option<&'static str>,
    pub packages: Vec<Package>,
    /// Files that could not be read.
    pub unread: usize,
    /// Every file that is not ignored, relative to the root.
    files: HashMap<PathBuf, Stamp>,
    parsed: HashMap<PathBuf, (Stamp, Parsed)>,
    /// By file, relative to the root.
    mounts: HashMap<PathBuf, Vec<Mount>>,
    /// Tests and targets that only runs told of (FR-003).
    found: Vec<Added>,
}

/// A test that a run told of.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Added {
    id: TestId,
    /// The file of its target.
    file: Arc<Path>,
    /// It is a case of a test, not a test of a group.
    case: bool,
}

/// Reads the folder's tests. Only reads files: never starts a program. What
/// did not change since `before` is not parsed again.
pub fn list_tests(root: &Path, before: Option<&FolderTests>, cancel: &AtomicBool) -> FolderTests {
    let files = Mutex::new(HashMap::new());
    crate::files::list_files(root, true, cancel, &|paths| {
        let stamped: Vec<_> = (paths.into_iter())
            // Also where no ignore file names it: these are others' tests.
            .filter(|path| !path.iter().any(|part| part == "node_modules"))
            .filter_map(|path| {
                let meta = std::fs::metadata(root.join(&path)).ok()?;
                let stamp = Stamp(meta.modified().ok(), meta.len());
                Some((path, stamp))
            })
            .collect();
        files
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(stamped);
    });
    let mut folder = FolderTests {
        root: root.to_path_buf(),
        files: files.into_inner().unwrap_or_else(|e| e.into_inner()),
        ..FolderTests::default()
    };
    let mut source = Source {
        root,
        files: &folder.files,
        before,
        parsed: HashMap::new(),
        unread: HashSet::new(),
        cancel,
    };
    let mut packages = rust::packages(&mut source);
    packages.extend(script::packages(&mut source));
    folder.unread = source.unread.len();
    folder.parsed = source.parsed;
    for (package, mounts) in packages {
        let at = folder.packages.len();
        for (file, target, path) in mounts {
            folder.mounts.entry(file).or_default().push(Mount {
                package: at,
                target,
                path,
            });
        }
        folder.packages.push(package);
    }
    folder.language = folder.packages.first().map(|p| match p.tool {
        Tool::Cargo => "Rust",
        _ if folder.files.contains_key(Path::new("tsconfig.json")) => "TypeScript",
        _ => "JavaScript",
    });
    folder
}

/// A package, and for each of its files the target and module it is.
type Found = (Package, Vec<(PathBuf, usize, Vec<String>)>);

/// The files of a folder, and those already parsed.
struct Source<'a> {
    root: &'a Path,
    files: &'a HashMap<PathBuf, Stamp>,
    before: Option<&'a FolderTests>,
    parsed: HashMap<PathBuf, (Stamp, Parsed)>,
    unread: HashSet<PathBuf>,
    cancel: &'a AtomicBool,
}

impl Source<'_> {
    fn has(&self, file: &Path) -> bool {
        self.files.contains_key(file)
    }

    fn text(&mut self, file: &Path) -> Option<String> {
        let text = std::fs::read_to_string(self.root.join(file)).ok();
        if text.is_none() {
            self.unread.insert(file.to_path_buf());
        }
        text
    }

    /// The files named `name`, those nearest the root first.
    fn named(&self, name: &str) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = (self.files.keys())
            .filter(|f| f.file_name().is_some_and(|n| n == name))
            .cloned()
            .collect();
        found.sort_by_key(|f| (f.components().count(), f.clone()));
        found
    }

    /// Parses those of `files` that were not, on a few threads.
    fn parse(&mut self, files: &[PathBuf], parse: fn(&Path, &str) -> Vec<Raw>) {
        let mut todo = Vec::new();
        for file in files {
            let Some(stamp) = self.files.get(file) else {
                continue;
            };
            if self.parsed.contains_key(file) || self.unread.contains(file) {
                continue;
            }
            match self.before.and_then(|b| b.parsed.get(file)) {
                Some(old) if old.0 == *stamp => {
                    self.parsed.insert(file.clone(), old.clone());
                }
                _ => todo.push((file, *stamp)),
            }
        }
        let next = AtomicUsize::new(0);
        let done = Mutex::new(Vec::new());
        let work = || {
            while let Some((file, stamp)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                if self.cancel.load(Ordering::Relaxed) {
                    return;
                }
                let text = std::fs::read_to_string(self.root.join(file)).ok();
                let parsed = text.map(|text| Arc::new(parse(file, &text)));
                (done.lock().unwrap_or_else(|e| e.into_inner())).push((*file, *stamp, parsed));
            }
        };
        if todo.len() < THREADS {
            work();
        } else {
            std::thread::scope(|scope| {
                for _ in 0..THREADS {
                    scope.spawn(work);
                }
            });
        }
        let done = done.into_inner().unwrap_or_else(|e| e.into_inner());
        for (file, stamp, parsed) in done {
            match parsed {
                Some(parsed) => {
                    self.parsed.insert(file.clone(), (stamp, parsed));
                }
                None => {
                    self.unread.insert(file.clone());
                }
            }
        }
    }
}

/// `path` without its `.` and `..`, to compare it with the files listed.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

impl Raw {
    fn item(&self, file: &Arc<Path>) -> Item {
        Item {
            name: self.name.clone(),
            kind: match self.kind {
                RawKind::Test => ItemKind::Test,
                RawKind::Group => ItemKind::Group,
                RawKind::File(_) => ItemKind::Module,
            },
            file: file.clone(),
            line: self.line,
            end_line: self.end_line,
            skipped: self.skipped,
            pattern: self.pattern.clone(),
            children: self.children.iter().map(|c| c.item(file)).collect(),
        }
    }
}

impl Item {
    pub fn is_test(&self) -> bool {
        self.kind == ItemKind::Test
    }

    /// Whether there is a test in it.
    fn has_tests(&self) -> bool {
        self.is_test() || self.children.iter().any(Self::has_tests)
    }
}

/// Drops the groups that hold no test.
fn prune(items: &mut Vec<Item>) {
    items.retain_mut(|item| {
        prune(&mut item.children);
        item.has_tests()
    });
}

impl FolderTests {
    /// The directories whose files are looked at, for watching.
    pub fn dirs(&self) -> Vec<PathBuf> {
        let mut dirs = HashSet::from([self.root.clone()]);
        for file in self.files.keys() {
            for dir in file.ancestors().skip(1) {
                if !dirs.insert(self.root.join(dir)) {
                    break;
                }
            }
        }
        dirs.into_iter().map(|d| plain(&d)).collect()
    }

    /// Whether no test was found.
    pub fn is_empty(&self) -> bool {
        (self.packages.iter().flat_map(|p| &p.targets)).all(|t| t.items.is_empty())
    }

    /// Takes over what runs told of before this listing, unless the file of
    /// its target, or a module or test it is in, was there and is gone.
    pub fn keep_found(&mut self, before: &Self) {
        for added in &before.found {
            let file = added.file.strip_prefix(&self.root).unwrap_or(&added.file);
            let mut gone = before.files.contains_key(file) && !self.files.contains_key(file);
            for end in 1..added.id.path.len() {
                let outer = added.id.with(added.id.path[..end].to_vec());
                let read = (before.find(&outer))
                    .is_some_and(|item| item.line > 0 || item.kind == ItemKind::Module);
                gone |= read && self.find(&outer).is_none();
            }
            if !gone {
                self.add(added.clone());
            }
        }
    }

    fn add(&mut self, added: Added) {
        let Some(package) = self.package_at(&added.id) else {
            return;
        };
        let targets = &mut self.packages[package].targets;
        let kind = &added.id.target;
        let at = targets.iter().position(|t| t.kind == *kind);
        let at = at.unwrap_or_else(|| {
            targets.push(Target {
                kind: kind.clone(),
                file: added.file.clone(),
                program: match kind {
                    TargetKind::Bin(name) | TargetKind::Test(name) => name.replace('-', "_"),
                    _ => String::new(),
                },
                features: Vec::new(),
                items: Vec::new(),
            });
            targets.len() - 1
        });
        let mut items = &mut targets[at].items;
        let mut new = false;
        for (at, name) in added.id.path.iter().enumerate() {
            let last = at + 1 == added.id.path.len();
            let found = items.iter().position(|i| i.name == *name);
            let at = match found {
                Some(at) => at,
                None if added.case && !last => return,
                None => {
                    new = true;
                    items.push(Item {
                        name: name.clone(),
                        kind: match last {
                            true => ItemKind::Test,
                            false => ItemKind::Group,
                        },
                        file: added.file.clone(),
                        line: 0,
                        end_line: 0,
                        skipped: false,
                        pattern: None,
                        children: Vec::new(),
                    });
                    items.len() - 1
                }
            };
            items = &mut items[at].children;
        }
        if new || added.id.path.is_empty() {
            self.found.push(added);
        }
    }

    /// The files that are not as in `before`, each with the time it was
    /// written, or `None` when it is gone.
    pub fn changed_since(&self, before: &Self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let written = (self.files.iter()).filter(|(file, stamp)| {
            // One that is new to the list may be old: its time tells.
            before.files.get(*file) != Some(stamp)
        });
        let gone = before.files.keys().filter(|f| !self.files.contains_key(*f));
        (written.map(|(file, stamp)| (self.root.join(file), stamp.0)))
            .chain(gone.map(|file| (self.root.join(file), None)))
            .collect()
    }

    /// The id of a target of package `package`.
    fn target_id(&self, package: &Package, kind: &TargetKind) -> TestId {
        let dir = package.dir.strip_prefix(&self.root);
        TestId {
            root: self.root.as_path().into(),
            package: dir.unwrap_or(&package.dir).into(),
            target: kind.clone(),
            path: Vec::new(),
        }
    }

    /// The package that an id names.
    pub fn package(&self, id: &TestId) -> Option<&Package> {
        self.package_at(id).map(|at| &self.packages[at])
    }

    fn package_at(&self, id: &TestId) -> Option<usize> {
        let dir = plain(&self.root.join(&id.package));
        let script = matches!(id.target, TargetKind::File(_));
        (self.packages.iter()).position(|p| p.dir == dir && script == (p.tool != Tool::Cargo))
    }

    pub fn target(&self, id: &TestId) -> Option<&Target> {
        let package = self.package(id)?;
        package.targets.iter().find(|t| t.kind == id.target)
    }

    pub fn find(&self, id: &TestId) -> Option<&Item> {
        let (first, rest) = id.path.split_first()?;
        let items = &self.target(id)?.items;
        let mut item = items.iter().find(|i| i.name == *first)?;
        for name in rest {
            item = item.children.iter().find(|i| i.name == *name)?;
        }
        Some(item)
    }

    /// Every test that `pick` holds, in the order of the files.
    pub fn tests_in(&self, pick: &Pick) -> Vec<TestId> {
        let mut out = Vec::new();
        self.each_test(|id, _| {
            if pick.holds(id) {
                out.push(id.clone());
            }
        });
        out
    }

    fn each_test<'a>(&'a self, mut each: impl FnMut(&TestId, &'a Item)) {
        fn inside<'a>(
            items: &'a [Item],
            id: &mut TestId,
            each: &mut impl FnMut(&TestId, &'a Item),
        ) {
            for item in items {
                id.path.push(item.name.clone());
                // One with cases stands for them.
                if item.is_test() && item.children.is_empty() {
                    each(id, item);
                }
                inside(&item.children, id, each);
                id.path.pop();
            }
        }
        for package in &self.packages {
            let root = self.target_id(package, &TargetKind::Lib);
            for target in &package.targets {
                let mut id = root.clone();
                id.target = target.kind.clone();
                inside(&target.items, &mut id, &mut each);
            }
        }
    }

    /// Whether a file holds, or may come to hold, tests that a mark can show.
    pub fn knows(&self, file: &Path) -> bool {
        (file.strip_prefix(&self.root)).is_ok_and(|file| self.mounts.contains_key(file))
    }

    /// The tests and groups of one file as `text` has them, which may not be
    /// saved, outermost first. A file in two targets has each twice.
    pub fn items_of(&self, file: &Path, text: &str) -> Vec<(TestId, Item)> {
        fn flat(id: &TestId, items: Vec<Item>, out: &mut Vec<(TestId, Item)>) {
            for item in items {
                let mut path = id.path.clone();
                path.push(item.name.clone());
                let id = id.with(path);
                let children = item.children.clone();
                if item.kind != ItemKind::Module {
                    out.push((id.clone(), item));
                }
                flat(&id, children, out);
            }
        }
        let Ok(relative) = file.strip_prefix(&self.root) else {
            return Vec::new();
        };
        let Some(mounts) = self.mounts.get(relative) else {
            return Vec::new();
        };
        let raw = match relative.extension().is_some_and(|e| e == "rs") {
            true => rust::parse(relative, text),
            false => script::parse(relative, text),
        };
        let shared: Arc<Path> = file.into();
        let mut items: Vec<Item> = raw.iter().map(|r| r.item(&shared)).collect();
        prune(&mut items);
        let mut out = Vec::new();
        for mount in mounts {
            let package = &self.packages[mount.package];
            let id = self.target_id(package, &package.targets[mount.target].kind);
            flat(&id.with(mount.path.clone()), items.clone(), &mut out);
        }
        out
    }
}

/// The innermost test or group around `line`.
pub fn at_line(items: &[(TestId, Item)], line: u32) -> Option<&TestId> {
    (items.iter())
        .filter(|(_, item)| item.line <= line && line <= item.end_line)
        .min_by_key(|(id, item)| (item.end_line - item.line, usize::MAX - id.path.len()))
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests;
