//! The language servers of one window (data-model.md `Registry`): one slot
//! per `(folder, server)`, the open documents they share, the diagnostics
//! they publish, and the requests the editor makes.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::future::Future;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use lsp_types::{
    CallHierarchyServerCapability, CodeActionProviderCapability, CompletionResponse,
    DocumentSymbolResponse, GotoDefinitionResponse, ImplementationProviderCapability, OneOf,
    ServerCapabilities, TypeDefinitionProviderCapability, WorkspaceSymbolResponse,
};
use serde_json::{Value, json};

use crate::actions::{Action, Group, Picked};
use crate::calls::{self, Call, Calls, Direction};
use crate::change::{ApplyReply, Change, ChangeError, Raw, Refused, Snapshot};
use crate::completion::{CompletionItem, CompletionList, Resolved};
use crate::convert::{self, path_to_uri};
use crate::defs::{Package, Program, ServerDef, servers_for};
use crate::diagnostics::{Diagnostic, Reported, Store};
use crate::document::{Document, Edit, diff, reduce};
use crate::install;
use crate::plan::{FolderPlan, FolderSwitch};
use crate::server::{Request, Server, Transport, no_answer, read_small, spawn_process};
use crate::signature::Signatures;
use crate::symbols::{Symbol, WorkspaceSymbol, symbol_chain};
use crate::{ServerKey, ServerState};

/// Requests the user waits for give up after this (FR-016).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A second crash within this time leaves a server failed (US1 s8).
const CRASH_WINDOW: Duration = Duration::from_secs(60);

/// What the servers of a file answer (`084`, `075`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Offers {
    pub definition: bool,
    pub type_definition: bool,
    pub implementation: bool,
    pub references: bool,
    pub code_action: bool,
    pub rename: bool,
    pub format: bool,
    pub format_selection: bool,
    pub signature: bool,
    pub calls: bool,
}

/// Whether servers can answer for a file (`078`), with their names, the
/// first to answer first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// The folder is off or not trusted, or the file is in none.
    Off,
    /// None is defined for this kind of file.
    NoServer,
    /// It starts, is stopped or turned off by itself, is not installed or
    /// failed.
    NotReady(String),
    Ready(Vec<String>),
}

impl Standing {
    /// Why no server answers; `None` when one is ready. `folder` is the name
    /// of the file's folder.
    pub fn reason(&self, folder: &str) -> Option<String> {
        match self {
            Self::Off => Some(format!("Language servers are off for {folder}")),
            Self::NoServer => Some("No language server for this file".into()),
            Self::NotReady(server) => Some(format!("{server} is not ready")),
            Self::Ready(_) => None,
        }
    }
}

/// A file and a place in it (data-model.md `Location`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    /// UTF-8 bytes of the file's text.
    pub range: Range<usize>,
    /// 1-based line and column (characters) of the start.
    pub line: u32,
    pub column: u32,
    /// The text of that line, for lists.
    pub text: String,
    /// Outside every workspace folder: a dependency or the standard
    /// library, opened read only (US5 s6).
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoverBlock {
    Code { language: String, text: String },
    Markdown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverInfo {
    pub blocks: Vec<HoverBlock>,
    pub range: Option<Range<usize>>,
}

/// What servers report, for the window to pump into [`Registry::handle`].
#[derive(Debug)]
pub enum LspEvent {
    State {
        server: ServerKey,
        generation: u64,
        state: ServerState,
    },
    Diagnostics {
        path: PathBuf,
        server: ServerKey,
        generation: u64,
        items: Vec<Diagnostic>,
    },
    Exited {
        server: ServerKey,
        generation: u64,
        reason: String,
        /// Coris stopped it.
        expected: bool,
    },
    /// A server asks for a change, while a command the user picked runs on
    /// it; the window makes it and answers (`075` R4).
    ApplyEdit {
        server: ServerKey,
        change: Result<Change, Refused>,
        reply: ApplyReply,
    },
    /// A start finished (program found and spawned, or not).
    Started(Started),
}

/// The outcome of starting a server, opaque to the window.
pub struct Started {
    key: ServerKey,
    generation: u64,
    result: Result<Server, StartError>,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started")
            .field("key", &self.key)
            .field("ok", &self.result.is_ok())
            .finish()
    }
}

/// How servers are started.
#[derive(Clone)]
pub enum Launcher {
    /// Real programs (FR-021).
    Process,
    /// The scripted fake of [`crate::testing`], in process.
    #[cfg(any(test, feature = "test-support"))]
    Fake(Arc<dyn Fn(&ServerDef) -> crate::testing::Script + Send + Sync>),
    /// As `Fake`, but a catalogue server runs only once its package is
    /// installed in the data folder (`053` tests).
    #[cfg(any(test, feature = "test-support"))]
    FakeInstalled(Arc<dyn Fn(&ServerDef) -> crate::testing::Script + Send + Sync>),
}

struct Slot {
    def: ServerDef,
    state: ServerState,
    server: Option<Server>,
    generation: u64,
    crashes: Vec<Instant>,
    /// Stopped from the menu for this run.
    stopped: bool,
}

struct Folder {
    plan: FolderPlan,
    slots: BTreeMap<String, Slot>,
}

pub(crate) struct OpenDoc {
    doc: Arc<Mutex<Document>>,
    views: usize,
    /// How many times it is lent (`078` R3).
    lent: usize,
}

pub(crate) type Docs = Arc<Mutex<BTreeMap<PathBuf, OpenDoc>>>;

pub struct Registry {
    env: Vec<(OsString, OsString)>,
    data_dir: PathBuf,
    launcher: Launcher,
    folders: BTreeMap<PathBuf, Folder>,
    /// Files outside every folder opened from a server's answer, and the
    /// folder whose servers serve them (US5 s6).
    adopted: BTreeMap<PathBuf, PathBuf>,
    /// The servers each folder has files for (its scan): a folder that is
    /// on starts them all, without waiting for a file to open.
    languages: BTreeMap<PathBuf, BTreeSet<String>>,
    docs: Docs,
    store: Store,
    events: UnboundedSender<LspEvent>,
    receiver: Option<UnboundedReceiver<LspEvent>>,
    next_generation: u64,
    timeout: Duration,
}

impl Registry {
    /// `env` is the environment servers get (the login environment).
    pub fn new(env: Vec<(OsString, OsString)>, data_dir: PathBuf, launcher: Launcher) -> Self {
        let (events, receiver) = unbounded();
        Self {
            env,
            data_dir,
            launcher,
            folders: BTreeMap::new(),
            adopted: BTreeMap::new(),
            languages: BTreeMap::new(),
            docs: Arc::default(),
            store: Store::default(),
            events,
            receiver: Some(receiver),
            next_generation: 0,
            timeout: REQUEST_TIMEOUT,
        }
    }

    /// The servers `folder` has files for, from its scan: when the folder
    /// is on, each starts now rather than when one of its files opens.
    pub fn set_languages(&mut self, folder: &Path, servers: BTreeSet<String>) {
        self.languages.insert(folder.to_path_buf(), servers);
        self.ensure(folder, false);
    }

    /// The login environment, once read; servers started later get it.
    pub fn set_env(&mut self, env: Vec<(OsString, OsString)>) {
        self.env = env;
    }

    /// A shorter [`REQUEST_TIMEOUT`], for tests.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The events to pump into [`handle`](Self::handle); once.
    pub fn take_events(&mut self) -> Option<UnboundedReceiver<LspEvent>> {
        self.receiver.take()
    }

    // --- Folders -------------------------------------------------------

    /// Applies a folder's plan: stops what it no longer allows (within the
    /// stop grace), and starts allowed servers that have an open document.
    pub fn apply(&mut self, plan: FolderPlan) {
        let folder = plan.folder.clone();
        let entry = self
            .folders
            .entry(folder.clone())
            .or_insert_with(|| Folder {
                plan: plan.clone(),
                slots: BTreeMap::new(),
            });
        entry.plan = plan;
        let plan = entry.plan.clone();
        // Slots that disappeared or whose program changed.
        let names: Vec<String> = entry.slots.keys().cloned().collect();
        for name in names {
            let keep = plan
                .server(&name)
                .is_some_and(|p| entry.slots.get(&name).is_some_and(|slot| slot.def == p.def));
            if !keep {
                if let Some(slot) = entry.slots.remove(&name) {
                    drop(slot.server);
                }
                self.store.clear_server(&key(&folder, &name));
            }
        }
        let entry = self.folders.get_mut(&folder).expect("just inserted");
        for planned in &plan.servers {
            let slot = entry.slots.entry(planned.def.name.clone()).or_insert(Slot {
                def: planned.def.clone(),
                state: ServerState::Off,
                server: None,
                generation: 0,
                crashes: Vec::new(),
                stopped: false,
            });
            if !plan.allows(&planned.def.name) {
                slot.server = None;
                slot.state = ServerState::Off;
                slot.stopped = false;
                slot.crashes.clear();
                self.store.clear_server(&key(&folder, &planned.def.name));
            }
        }
        self.ensure(&folder, false);
    }

    /// Stops every server of a folder no longer in the workspace.
    pub fn remove_folder(&mut self, folder: &Path) {
        self.languages.remove(folder);
        if let Some(entry) = self.folders.remove(folder) {
            for name in entry.slots.keys() {
                self.store.clear_server(&key(folder, name));
            }
        }
    }

    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        self.folders.keys().map(PathBuf::as_path)
    }

    pub fn plan(&self, folder: &Path) -> Option<&FolderPlan> {
        self.folders.get(folder).map(|f| &f.plan)
    }

    /// The innermost workspace folder holding `path` (FR-005), or the
    /// folder that adopted it.
    pub fn folder_of(&self, path: &Path) -> Option<&Path> {
        self.folders
            .keys()
            .filter(|f| path.starts_with(f))
            .max_by_key(|f| f.components().count())
            .or_else(|| {
                self.adopted
                    .get(path)
                    .filter(|f| self.folders.contains_key(*f))
            })
            .map(PathBuf::as_path)
    }

    /// `path`, outside every folder, is served by `folder`'s servers: the
    /// definition one of them answered with (US5 s6).
    pub fn adopt(&mut self, path: &Path, folder: &Path) {
        if self.folders.keys().all(|f| !path.starts_with(f)) {
            self.adopted
                .insert(path.to_path_buf(), folder.to_path_buf());
        }
    }

    pub fn state(&self, key: &ServerKey) -> ServerState {
        self.folders
            .get(&key.project_root)
            .and_then(|f| f.slots.get(&key.server))
            .map_or(ServerState::Off, |s| s.state.clone())
    }

    /// Every server of `folder` with its state, in the plan's order.
    pub fn servers(&self, folder: &Path) -> Vec<(ServerDef, ServerState)> {
        let Some(entry) = self.folders.get(folder) else {
            return Vec::new();
        };
        entry
            .plan
            .servers
            .iter()
            .filter_map(|p| {
                let slot = entry.slots.get(&p.def.name)?;
                Some((slot.def.clone(), slot.state.clone()))
            })
            .collect()
    }

    /// Running servers in the window.
    pub fn running(&self) -> usize {
        self.all_slots()
            .filter(|(_, s)| s.state.is_running())
            .count()
    }

    fn all_slots(&self) -> impl Iterator<Item = (&Path, &Slot)> {
        self.folders
            .iter()
            .flat_map(|(f, e)| e.slots.values().map(move |s| (f.as_path(), s)))
    }

    /// Every slot's key and state, for the status bar.
    pub fn states(&self) -> Vec<(ServerKey, ServerState)> {
        self.all_slots()
            .map(|(f, s)| (key(f, &s.def.name), s.state.clone()))
            .collect()
    }

    /// The server's log, for View Logs.
    pub fn log(&self, key: &ServerKey) -> Vec<String> {
        self.slot(key)
            .and_then(|s| s.server.as_ref())
            .map(Server::log)
            .unwrap_or_default()
    }

    fn slot(&self, key: &ServerKey) -> Option<&Slot> {
        self.folders.get(&key.project_root)?.slots.get(&key.server)
    }

    fn slot_mut(&mut self, key: &ServerKey) -> Option<&mut Slot> {
        self.folders
            .get_mut(&key.project_root)?
            .slots
            .get_mut(&key.server)
    }

    // --- Starting and stopping ----------------------------------------

    /// Starts each allowed server of `folder` that serves an open document
    /// (or every allowed one with `all`).
    fn ensure(&mut self, folder: &Path, all: bool) {
        let open: Vec<PathBuf> = self
            .docs
            .lock()
            .expect("docs lock")
            .iter()
            // A file only lent starts no server (`078` FR-009).
            .filter(|(_, open)| open.views > 0)
            .map(|(path, _)| path.clone())
            .collect();
        let Some(entry) = self.folders.get(folder) else {
            return;
        };
        let mut to_start = Vec::new();
        for (name, slot) in &entry.slots {
            if !entry.plan.allows(name) || slot.stopped || slot.server.is_some() {
                continue;
            }
            if matches!(
                slot.state,
                ServerState::Starting { .. }
                    | ServerState::NotInstalled
                    | ServerState::Failed { .. }
            ) {
                continue;
            }
            let wanted = all
                || self.languages.get(folder).is_some_and(|l| l.contains(name))
                || open
                    .iter()
                    .any(|p| slot.def.serves(p) && self.folder_of(p) == Some(folder));
            if wanted {
                to_start.push(name.clone());
            }
        }
        for name in to_start {
            self.start_slot(&key(folder, &name));
        }
    }

    fn start_slot(&mut self, key: &ServerKey) {
        self.next_generation += 1;
        let generation = self.next_generation;
        let (env, data_dir, launcher, events) = (
            self.env.clone(),
            self.data_dir.clone(),
            self.launcher.clone(),
            self.events.clone(),
        );
        let updates = self
            .folders
            .get(&key.project_root)
            .is_some_and(|f| f.plan.auto_download);
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        slot.generation = generation;
        slot.state = ServerState::Starting { progress: None };
        let def = slot.def.clone();
        let key = key.clone();
        std::thread::Builder::new()
            .name(format!("coris-lsp-start-{}", def.name))
            .spawn(move || {
                let result =
                    transport(&def, &key.project_root, &env, &data_dir, &launcher, updates)
                        .map(|t| Server::connect(key.clone(), generation, t, events.clone()));
                let _ = events.unbounded_send(LspEvent::Started(Started {
                    key,
                    generation,
                    result,
                }));
            })
            .expect("spawn a language server start thread");
    }

    /// Stops a server for this run (menu Stop Server); settings unchanged.
    pub fn stop(&mut self, key: &ServerKey) {
        if let Some(slot) = self.slot_mut(key) {
            slot.server = None;
            slot.stopped = true;
            slot.state = ServerState::Stopped;
        }
        self.store.clear_server(key);
    }

    /// Starts a server stopped or failed (menu Start, Restart, Retry).
    pub fn start(&mut self, key: &ServerKey) {
        let allowed = self
            .folders
            .get(&key.project_root)
            .is_some_and(|f| f.plan.allows(&key.server));
        let Some(slot) = self.slot_mut(key) else {
            return;
        };
        slot.stopped = false;
        slot.crashes.clear();
        slot.server = None;
        slot.state = ServerState::Off;
        if allowed {
            self.start_slot(key);
        }
    }

    pub fn restart(&mut self, key: &ServerKey) {
        self.store.clear_server(key);
        self.start(key);
    }

    /// Restarts every running or failed server of `folder`.
    pub fn restart_folder(&mut self, folder: &Path) {
        let keys: Vec<ServerKey> = self
            .servers(folder)
            .into_iter()
            .filter(|(_, s)| !matches!(s, ServerState::Off | ServerState::Stopped))
            .map(|(d, _)| key(folder, &d.name))
            .collect();
        for k in keys {
            self.restart(&k);
        }
    }

    // --- Events --------------------------------------------------------

    /// Folds one event into the registry. Returns whether the views should
    /// redraw.
    pub fn handle(&mut self, event: LspEvent) -> bool {
        match event {
            LspEvent::Started(started) => self.started(started),
            // Changes are the window's to make; dropped, it is refused.
            LspEvent::ApplyEdit { .. } => false,
            LspEvent::State {
                server,
                generation,
                state,
            } => match self.slot_mut(&server) {
                // Before the server exists only a download reports.
                Some(slot)
                    if slot.generation == generation
                        && !slot.stopped
                        && (slot.server.is_some() || slot.state.is_busy()) =>
                {
                    slot.state = state;
                    true
                }
                _ => false,
            },
            LspEvent::Diagnostics {
                path,
                server,
                generation,
                items,
            } => {
                let live = self
                    .slot(&server)
                    .is_some_and(|s| s.generation == generation && s.server.is_some());
                if live {
                    self.store.set(&path, &server, items);
                }
                live
            }
            LspEvent::Exited {
                server,
                generation,
                reason,
                expected,
            } => {
                let Some(slot) = self.slot_mut(&server) else {
                    return false;
                };
                if slot.generation != generation || slot.server.is_none() || expected {
                    return false;
                }
                slot.server = None;
                let now = Instant::now();
                slot.crashes
                    .retain(|t| now.duration_since(*t) < CRASH_WINDOW);
                let was_running = slot.state.is_running();
                slot.crashes.push(now);
                let again = was_running && slot.crashes.len() == 1;
                slot.state = ServerState::Failed { reason };
                self.store.clear_server(&server);
                if again {
                    // One automatic restart; the documents are sent again
                    // when it is up.
                    self.start_slot(&server);
                }
                true
            }
        }
    }

    fn started(&mut self, started: Started) -> bool {
        let Started {
            key,
            generation,
            result,
        } = started;
        let docs = self.docs.clone();
        let allowed = self
            .folders
            .get(&key.project_root)
            .is_some_and(|f| f.plan.allows(&key.server));
        let folder_of = |p: &Path| self.folder_of(p).map(Path::to_path_buf);
        let open: Vec<(PathBuf, Option<PathBuf>)> = docs
            .lock()
            .expect("docs lock")
            .keys()
            .map(|p| (p.clone(), folder_of(p)))
            .collect();
        let Some(slot) = self.slot_mut(&key) else {
            return false;
        };
        if slot.generation != generation || slot.stopped || !allowed {
            return false;
        }
        match result {
            Ok(server) => {
                let docs = docs.lock().expect("docs lock");
                for (path, folder) in open {
                    if slot.def.serves(&path)
                        && folder.as_deref() == Some(&key.project_root)
                        && let Some(open) = docs.get(&path)
                    {
                        server.open(&path, open.doc.clone(), &slot.def.language_id_for(&path));
                    }
                }
                slot.server = Some(server);
            }
            Err(StartError::NotInstalled) => slot.state = ServerState::NotInstalled,
            Err(StartError::Failed(reason)) => slot.state = ServerState::Failed { reason },
        }
        true
    }

    /// `package` was installed: its servers waiting for it start in the
    /// folders that are on (`053` US1 s3, US2 s5).
    pub fn installed(&mut self, package: Package) {
        let folders: Vec<PathBuf> = self.folders.keys().cloned().collect();
        for folder in folders {
            let entry = self.folders.get_mut(&folder).expect("listed");
            for slot in entry.slots.values_mut() {
                if slot.def.package() == Some(package) && slot.state == ServerState::NotInstalled {
                    slot.state = ServerState::Off;
                }
            }
            self.ensure(&folder, false);
        }
    }

    /// `package` was uninstalled: its servers stop, and start again only
    /// from another copy (`053` US4 s2).
    pub fn removed(&mut self, package: Package) {
        let folders: Vec<PathBuf> = self.folders.keys().cloned().collect();
        for folder in folders {
            let entry = self.folders.get_mut(&folder).expect("listed");
            let mut cleared = Vec::new();
            for (name, slot) in entry.slots.iter_mut() {
                if slot.def.package() == Some(package) && !slot.stopped {
                    slot.server = None;
                    slot.crashes.clear();
                    if slot.state != ServerState::Off {
                        slot.state = ServerState::Off;
                    }
                    cleared.push(name.clone());
                }
            }
            for name in cleared {
                self.store.clear_server(&key(&folder, &name));
            }
            self.ensure(&folder, false);
        }
    }

    // --- Documents -----------------------------------------------------

    /// The servers (ready or starting) that serve `path`, declared first.
    fn serving(&self, path: &Path) -> Vec<&Slot> {
        let Some(folder) = self.folder_of(path) else {
            return Vec::new();
        };
        let entry = &self.folders[folder];
        let defs: Vec<ServerDef> = entry.plan.servers.iter().map(|p| p.def.clone()).collect();
        servers_for(&defs, path)
            .into_iter()
            .filter_map(|d| entry.slots.get(&d.name))
            .filter(|s| s.server.is_some())
            .collect()
    }

    /// A view opened `path` with `text`. Split views of one file share one
    /// document: only the first sends `didOpen`.
    pub fn open(&mut self, path: &Path, text: &str) {
        let views = {
            let mut docs = self.docs.lock().expect("docs lock");
            docs.get_mut(path).map(|open| {
                open.views += 1;
                open.views
            })
        };
        match views {
            None => self.insert(path, text, (1, 0)),
            // Until now it was only lent, perhaps with another text.
            Some(1) => self.sync(path, text),
            Some(_) => return,
        }
        if let Some(folder) = self.folder_of(path).map(Path::to_path_buf) {
            self.ensure(&folder, false);
        }
    }

    /// Opens `path` for the servers that run, so that they can be asked
    /// about it. Starts none, now or later (`078` FR-009). Ended by
    /// [`give_back`](Self::give_back).
    pub fn lend(&mut self, path: &Path, text: &str) {
        let views = {
            let mut docs = self.docs.lock().expect("docs lock");
            docs.get_mut(path).map(|open| {
                open.lent += 1;
                open.views
            })
        };
        match views {
            None => self.insert(path, text, (0, 1)),
            Some(0) => self.sync(path, text),
            // A tab's text is the newest.
            Some(_) => {}
        }
    }

    pub fn give_back(&mut self, path: &Path) {
        self.release(path, |open| open.lent = open.lent.saturating_sub(1));
    }

    fn insert(&mut self, path: &Path, text: &str, (views, lent): (usize, usize)) {
        let doc = Arc::new(Mutex::new(Document::new(text.to_owned())));
        self.docs.lock().expect("docs lock").insert(
            path.to_path_buf(),
            OpenDoc {
                doc: doc.clone(),
                views,
                lent,
            },
        );
        self.store.opened(path, text);
        for slot in self.serving(path) {
            if let Some(server) = &slot.server {
                server.open(path, doc.clone(), &slot.def.language_id_for(path));
            }
        }
    }

    /// Edits made in the editor, in order (US2 s4, FR-007).
    pub fn edit(&mut self, path: &Path, edits: &[Edit]) {
        let Some(doc) = self.doc(path) else { return };
        let (old, new, changes, text) = {
            let mut doc = doc.lock().expect("document lock");
            let old = doc.version();
            let changes = doc.apply(edits);
            (old, doc.version(), changes, doc.text().to_owned())
        };
        self.store.edit(path, edits, &text);
        for slot in self.serving(path) {
            if let Some(server) = &slot.server {
                server.change(path, old, new, &changes, &text);
            }
        }
    }

    /// The editor's text of `path` is now `text` (typing, a reload, an
    /// agent's write): the differing span is sent as one change.
    pub fn sync(&mut self, path: &Path, text: &str) {
        let Some(doc) = self.doc(path) else { return };
        let edit = diff(doc.lock().expect("document lock").text(), text);
        if let Some(edit) = edit {
            self.edit(path, &[edit]);
        }
    }

    pub fn save(&mut self, path: &Path) {
        for slot in self.serving(path) {
            if let Some(server) = &slot.server {
                server.save(path);
            }
        }
    }

    /// A view of `path` closed; the last one closes the document, and the
    /// server goes back to the text on disk.
    pub fn close(&mut self, path: &Path) {
        self.release(path, |open| open.views = open.views.saturating_sub(1));
    }

    fn release(&mut self, path: &Path, one: impl Fn(&mut OpenDoc)) {
        {
            let mut docs = self.docs.lock().expect("docs lock");
            let Some(open) = docs.get_mut(path) else {
                return;
            };
            one(open);
            if open.views + open.lent > 0 {
                return;
            }
            docs.remove(path);
        }
        for slot in self.serving(path) {
            if let Some(server) = &slot.server {
                server.close(path);
            }
        }
    }

    /// Files changed, created or deleted on disk that are not open.
    pub fn files_changed(&mut self, paths: &[PathBuf]) {
        let open = self.docs.lock().expect("docs lock");
        for (folder, entry) in &self.folders {
            let changes: Vec<Value> = paths
                .iter()
                .filter(|p| p.starts_with(folder) && !open.contains_key(*p))
                .map(|p| {
                    let kind = if p.exists() { 2 } else { 3 };
                    json!({ "uri": path_to_uri(p), "type": kind })
                })
                .collect();
            if changes.is_empty() {
                continue;
            }
            for slot in entry.slots.values() {
                if let Some(server) = &slot.server {
                    server.notify(
                        "workspace/didChangeWatchedFiles",
                        json!({ "changes": changes }),
                    );
                }
            }
        }
    }

    fn doc(&self, path: &Path) -> Option<Arc<Mutex<Document>>> {
        self.docs
            .lock()
            .expect("docs lock")
            .get(path)
            .map(|o| o.doc.clone())
    }

    /// The version of the open document, to tell stale answers apart.
    pub fn version(&self, path: &Path) -> Option<i32> {
        self.doc(path)
            .map(|d| d.lock().expect("document lock").version())
    }

    // --- Diagnostics ---------------------------------------------------

    pub fn diagnostics(&self, path: &Path) -> Vec<Diagnostic> {
        self.store.for_path(path)
    }

    pub fn diagnostics_generation(&self, path: &Path) -> u64 {
        self.store.generation(path)
    }

    pub fn problems(&self, folder: &Path) -> Vec<(PathBuf, Diagnostic)> {
        self.store.rows(folder)
    }

    pub fn counts(&self, folder: &Path) -> (usize, usize) {
        self.store.counts(folder)
    }

    // --- Problems of tasks (`076`) -------------------------------------

    /// A run of `task` starts in `root`, a folder or a worktree of `folder`;
    /// `name` is shown as the source of its problems.
    pub fn begin_run(&mut self, id: u64, task: &str, name: &str, folder: &Path, root: &Path) {
        self.store.begin_run(id, task, name, folder, root);
    }

    /// Run `id` reported `found`; with `replace` that is all of it.
    pub fn report(&mut self, id: u64, found: &[Reported], replace: bool) {
        let docs = self.docs.lock().expect("docs lock");
        let text = |path: &Path| {
            let doc = docs.get(path)?.doc.lock().expect("document lock");
            Some(doc.text().to_owned())
        };
        self.store.report(id, found, replace, text);
    }

    pub fn report_more(&mut self, id: u64) {
        self.store.report_more(id);
    }

    pub fn has_more(&self, root: &Path) -> bool {
        self.store.has_more(root)
    }

    pub fn run_count(&self, id: u64) -> usize {
        self.store.run_count(id)
    }

    pub fn run_errors(&self, id: u64) -> Vec<(&Path, &Diagnostic)> {
        self.store.run_errors(id)
    }

    pub fn task_count(&self, root: &Path) -> usize {
        self.store.task_count(root)
    }

    pub fn clear_reported(&mut self, root: &Path) {
        self.store.clear_reported(root);
    }

    /// Forgets the runs of folders `keep` does not name.
    pub fn keep_folders(&mut self, keep: impl Fn(&Path) -> bool) {
        self.store.keep_folders(keep);
    }

    /// The folder or worktree of a run that `path` belongs to.
    pub fn run_root_of(&self, path: &Path) -> Option<&Path> {
        self.store.root_of(path)
    }

    // --- Requests ------------------------------------------------------

    /// The first ready server for `path` whose capabilities pass `has`.
    fn pick(
        &self,
        path: &Path,
        has: impl Fn(&ServerCapabilities) -> bool,
    ) -> Option<(&Server, Arc<Mutex<Document>>)> {
        let doc = self.doc(path)?;
        self.serving(path).into_iter().find_map(|slot| {
            let server = slot.server.as_ref()?;
            let caps = server.capabilities()?;
            has(&caps).then(|| (server, doc.clone()))
        })
    }

    /// What the ready servers of `path` answer. Asks nobody.
    pub fn offers(&self, path: &Path) -> Offers {
        let mut offers = Offers::default();
        for slot in self.serving(path) {
            let Some(caps) = slot.server.as_ref().and_then(|s| s.capabilities()) else {
                continue;
            };
            offers.definition |= offers_definition(&caps);
            offers.type_definition |= offers_type_definition(&caps);
            offers.implementation |= offers_implementation(&caps);
            offers.references |= offers_references(&caps);
            offers.code_action |= offers_code_action(&caps);
            offers.rename |= offers_rename(&caps);
            offers.format |= offers_format(&caps);
            offers.format_selection |= offers_format_selection(&caps);
            offers.signature |= caps.signature_help_provider.is_some();
            offers.calls |= offers_calls(&caps);
        }
        offers
    }

    /// Whether servers can answer for `path`. Asks nobody.
    pub fn standing(&self, path: &Path) -> Standing {
        let on = |f: &&Folder| f.plan.state == FolderSwitch::On;
        let folder = self.folder_of(path).and_then(|f| self.folders.get(f));
        let Some(folder) = folder.filter(on) else {
            return Standing::Off;
        };
        let defs = folder.plan.servers.iter().map(|p| &p.def);
        let names: Vec<&String> = defs.filter(|d| d.serves(path)).map(|d| &d.name).collect();
        let Some(first) = names.first() else {
            return Standing::NoServer;
        };
        let ready = |name: &&&String| {
            let server = folder.slots.get(**name).and_then(|s| s.server.as_ref());
            server.is_some_and(Server::is_ready)
        };
        let ready: Vec<String> = names.iter().filter(ready).map(|n| n.to_string()).collect();
        match ready.is_empty() {
            true => Standing::NotReady(first.to_string()),
            false => Standing::Ready(ready),
        }
    }

    /// The characters that open completion for `path`.
    pub fn completion_triggers(&self, path: &Path) -> Vec<String> {
        self.serving(path)
            .iter()
            .filter_map(|s| s.server.as_ref()?.capabilities())
            .filter_map(|c| c.completion_provider?.trigger_characters)
            .flatten()
            .collect()
    }

    /// The characters that open parameter hints for `path`.
    pub fn signature_triggers(&self, path: &Path) -> Vec<String> {
        self.serving(path)
            .iter()
            .filter_map(|s| s.server.as_ref()?.capabilities())
            .filter_map(|c| c.signature_help_provider?.trigger_characters)
            .flatten()
            .collect()
    }

    /// Whether some server answers hover for `path` (the editor hooks are
    /// installed only then).
    pub fn has_server(&self, path: &Path) -> bool {
        self.serving(path)
            .iter()
            .any(|s| s.server.as_ref().is_some_and(|server| server.is_ready()))
    }

    fn position(doc: &Mutex<Document>, offset: usize) -> (i32, Value) {
        let doc = doc.lock().expect("document lock");
        (doc.version(), json!(doc.position(offset)))
    }

    pub fn hover(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Option<HoverInfo>, String>> + Send + 'static + use<>>
    {
        let (server, doc) = self.pick(path, |c| c.hover_provider.is_some())?;
        let (version, position) = Self::position(&doc, offset);
        let request = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": path_to_uri(path) }, "position": position }),
            Some(self.timeout),
        );
        Some(async move {
            let value = request.await?;
            let doc = doc.lock().expect("document lock").clone();
            if doc.version() != version || value.is_null() {
                return Ok(None);
            }
            let hover: lsp_types::Hover =
                serde_json::from_value(value).map_err(|e| e.to_string())?;
            Ok(convert::hover(hover, &doc))
        })
    }

    /// What the call around `offset` takes; `Ok(None)`: there is none.
    pub fn signatures(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Option<Signatures>, String>> + Send + 'static + use<>>
    {
        let (server, doc) = self.pick(path, |c| c.signature_help_provider.is_some())?;
        let (_, position) = Self::position(&doc, offset);
        let request = server.request(
            "textDocument/signatureHelp",
            json!({ "textDocument": { "uri": path_to_uri(path) }, "position": position }),
            Some(self.timeout),
        );
        Some(async move {
            let help: Option<lsp_types::SignatureHelp> =
                serde_json::from_value(request.await?).map_err(|e| e.to_string())?;
            Ok(help.and_then(convert::signatures))
        })
    }

    fn locations_request(
        &self,
        method: &'static str,
        path: &Path,
        offset: usize,
        has: fn(&ServerCapabilities) -> bool,
        extra: Value,
    ) -> Option<impl Future<Output = Result<Vec<Location>, String>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, has)?;
        let (version, position) = Self::position(&doc, offset);
        let mut params = json!({
            "textDocument": { "uri": path_to_uri(path) }, "position": position
        });
        if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        let request = server.request(method, params, Some(self.timeout));
        let docs = self.docs.clone();
        let roots: Vec<PathBuf> = self.folders().map(Path::to_path_buf).collect();
        Some(async move {
            let value = request.await?;
            if doc.lock().expect("document lock").version() != version || value.is_null() {
                return Ok(Vec::new());
            }
            let targets = if method == "textDocument/references" {
                let list: Vec<lsp_types::Location> =
                    serde_json::from_value(value).map_err(|e| e.to_string())?;
                list.into_iter().map(|l| (l.uri, l.range)).collect()
            } else {
                let response: GotoDefinitionResponse =
                    serde_json::from_value(value).map_err(|e| e.to_string())?;
                convert::definition_targets(response)
            };
            let mut found = convert::locations(targets, &mut |p| doc_for(&docs, p));
            for l in &mut found {
                l.read_only = !roots.iter().any(|r| l.path.starts_with(r));
            }
            Ok(found)
        })
    }

    pub fn definition(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Vec<Location>, String>> + Send + 'static + use<>> {
        self.locations_request(
            "textDocument/definition",
            path,
            offset,
            offers_definition,
            Value::Null,
        )
    }

    pub fn type_definition(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Vec<Location>, String>> + Send + 'static + use<>> {
        self.locations_request(
            "textDocument/typeDefinition",
            path,
            offset,
            offers_type_definition,
            Value::Null,
        )
    }

    pub fn implementation(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Vec<Location>, String>> + Send + 'static + use<>> {
        self.locations_request(
            "textDocument/implementation",
            path,
            offset,
            offers_implementation,
            Value::Null,
        )
    }

    pub fn references(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Vec<Location>, String>> + Send + 'static + use<>> {
        self.locations_request(
            "textDocument/references",
            path,
            offset,
            offers_references,
            json!({ "context": { "includeDeclaration": true } }),
        )
    }

    /// Completion at `offset`; `trigger` is the character typed when it is
    /// one of the server's trigger characters.
    pub fn completion(
        &self,
        path: &Path,
        offset: usize,
        trigger: Option<&str>,
    ) -> Option<impl Future<Output = Result<CompletionList, String>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, |c| c.completion_provider.is_some())?;
        let (version, position) = Self::position(&doc, offset);
        let context = match trigger {
            Some(t) => json!({ "triggerKind": 2, "triggerCharacter": t }),
            None => json!({ "triggerKind": 1 }),
        };
        let name = server.name();
        let request = server.request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": path_to_uri(path) },
                    "position": position, "context": context }),
            None,
        );
        Some(async move {
            let value = request.await?;
            let doc = doc.lock().expect("document lock").clone();
            if doc.version() != version || value.is_null() {
                return Ok(CompletionList::default());
            }
            let response: CompletionResponse =
                serde_json::from_value(value).map_err(|e| e.to_string())?;
            Ok(CompletionList {
                server: name,
                ..convert::completions(response, &doc)
            })
        })
    }

    /// What the server has on `item`, which it may leave out of the list: its
    /// docs, and its import (`075` FR-013).
    pub fn resolve_completion(
        &self,
        path: &Path,
        item: &CompletionItem,
    ) -> Option<impl Future<Output = Result<Resolved, String>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, |c| c.completion_provider.is_some())?;
        let resolves = server.capabilities()?.completion_provider?.resolve_provider;
        let doc = doc.lock().expect("document lock").clone();
        let item = item.raw.0.clone();
        let request = (resolves == Some(true))
            .then(|| server.request("completionItem/resolve", item.clone(), None));
        Some(async move {
            let item = match request {
                Some(request) => request.await?,
                None => item,
            };
            let item = serde_json::from_value(item).map_err(|e| e.to_string())?;
            Ok(convert::resolved(item, &doc))
        })
    }

    /// One request for each ready server that offers code actions, in serving
    /// order; [`merge`](crate::actions::merge) joins the answers.
    ///
    /// `only_fixes` asks for the quick fixes of the problems at `range`, or
    /// of the nearest one on its line, from the servers that reported them.
    /// Without it, a cursor beside a problem gets that problem's fixes as
    /// well (`075` R7).
    pub fn code_actions(
        &self,
        path: &Path,
        range: Range<usize>,
        only_fixes: bool,
    ) -> Vec<(
        ServerKey,
        impl Future<Output = Result<Vec<Action>, String>> + Send + 'static + use<>,
    )> {
        let (Some(doc), Some(folder)) = (self.doc(path), self.folder_of(path)) else {
            return Vec::new();
        };
        let asked = Arc::new(snapshot(&self.docs));
        let problems = self.store.for_path(path);
        let text = doc.lock().expect("document lock").clone();
        let mut out = Vec::new();
        for slot in self.serving(path) {
            let key = key(folder, &slot.def.name);
            let Some(server) = slot.server.as_ref() else {
                continue;
            };
            if !server
                .capabilities()
                .is_some_and(|c| offers_code_action(&c))
            {
                continue;
            }
            let theirs: Vec<&Diagnostic> = problems
                .iter()
                .filter(|d| d.server.as_ref() == Some(&key))
                .collect();
            let touches = |d: &&&Diagnostic, r: &Range<usize>| {
                d.range.start <= r.end && r.start <= d.range.end
            };
            let line = text.line_column(range.start).0;
            let beside = theirs
                .iter()
                .filter(|_| range.is_empty() && !theirs.iter().any(|d| touches(&d, &range)))
                .filter(|d| (d.line..=text.line_column(d.range.end).0).contains(&line))
                .min_by_key(|d| {
                    let to = |x: usize| x.abs_diff(range.start);
                    to(d.range.start).min(to(d.range.end))
                })
                .map(|d| d.range.clone());
            let at_problem = theirs.iter().any(|d| touches(&d, &range));
            let ask = |range: Range<usize>, fixes: bool| {
                let known: Vec<&Value> = theirs
                    .iter()
                    .filter(|d| touches(d, &range))
                    .map(|d| &d.raw.0)
                    .collect();
                let mut context = json!({ "diagnostics": known, "triggerKind": 1 });
                if fixes {
                    context["only"] = json!(["quickfix"]);
                }
                if only_fixes {
                    context["triggerKind"] = json!(2);
                }
                server.request(
                    "textDocument/codeAction",
                    json!({
                        "textDocument": { "uri": path_to_uri(path) },
                        "range": { "start": text.position(range.start),
                                   "end": text.position(range.end) },
                        "context": context
                    }),
                    Some(self.timeout),
                )
            };
            let mut requests = Vec::new();
            if !only_fixes || at_problem {
                requests.push(ask(range.clone(), only_fixes));
            }
            requests.extend(beside.map(|range| ask(range, true)));
            if requests.is_empty() {
                continue;
            }
            let (server, asked, doc) = (key.clone(), asked.clone(), doc.clone());
            let version = text.version();
            out.push((key, async move {
                let answers = futures::future::join_all(requests).await;
                if doc.lock().expect("document lock").version() != version {
                    return Ok(Vec::new());
                }
                let mut found: Vec<Action> = Vec::new();
                let mut failed = None;
                for answer in answers {
                    match answer {
                        Ok(value) => {
                            for action in convert::code_actions(value, &server, &asked) {
                                let twice = |a: &Action| {
                                    (&a.title, a.group) == (&action.title, action.group)
                                };
                                // Asked twice, a fix may come twice.
                                if !(found.iter().any(twice) && action.group == Group::QuickFix) {
                                    found.push(action);
                                }
                            }
                        }
                        Err(e) => failed = Some(e),
                    }
                }
                match failed {
                    Some(e) if found.is_empty() => Err(e),
                    _ => Ok(found),
                }
            }));
        }
        out
    }

    fn server(&self, key: &ServerKey) -> Option<(&Server, ServerCapabilities)> {
        let server = self.slot(key)?.server.as_ref()?;
        Some((server, server.capabilities()?))
    }

    /// What `action` does, asked from its server when it did not say yet.
    pub fn pick_action(
        &self,
        action: &Action,
    ) -> Option<impl Future<Output = Result<Picked, ChangeError>> + Send + 'static + use<>> {
        let (server, caps) = self.server(&action.server)?;
        let raw = action.raw.0.clone();
        // A bare command has its name where an action has an object.
        let bare = raw.get("command").is_some_and(Value::is_string);
        let resolves = matches!(
            &caps.code_action_provider,
            Some(CodeActionProviderCapability::Options(o)) if o.resolve_provider == Some(true)
        );
        let resolve = (!bare && raw.get("edit").is_none_or(Value::is_null) && resolves)
            .then(|| server.request("codeAction/resolve", raw.clone(), Some(self.timeout)));
        let runs = caps.execute_command_provider.map(|p| p.commands);
        let (docs, asked) = (self.docs.clone(), action.asked.clone());
        Some(async move {
            let full = match resolve {
                Some(request) => request.await.map_err(ChangeError::Server)?,
                None => raw,
            };
            let edit = full.get("edit").filter(|e| !e.is_null()).cloned();
            let command = match bare {
                true => Some(full.clone()),
                false => full.get("command").filter(|c| !c.is_null()).cloned(),
            };
            let change = edit
                .map(|edit| convert::workspace_edit(edit, &asked, &docs))
                .transpose()
                .map_err(ChangeError::Refused)?;
            let known = command.filter(|c| {
                let name = c.get("command").and_then(Value::as_str).unwrap_or("");
                runs.iter().flatten().any(|r| r == name)
            });
            if change.is_none() && known.is_none() {
                return Err(ChangeError::Refused(Refused::Foreign));
            }
            Ok(Picked {
                change,
                command: known.map(Raw),
            })
        })
    }

    /// Runs the command of an entry. Only until this ends may its server
    /// ask for changes, as [`LspEvent::ApplyEdit`].
    pub fn run_command(
        &self,
        server: &ServerKey,
        command: &Raw,
    ) -> Option<impl Future<Output = Result<(), String>> + Send + 'static + use<>> {
        let (server, _) = self.server(server)?;
        let mut params = json!({ "command": command.0["command"] });
        if let Some(arguments) = command.0.get("arguments") {
            params["arguments"] = arguments.clone();
        }
        let docs = self.docs.clone();
        let request = server.run_command(params, snapshot(&docs), docs, self.timeout);
        Some(async move { request.await.map(|_| ()) })
    }

    /// The name at `offset` and where it is; `None` when it cannot be
    /// renamed.
    #[allow(clippy::type_complexity)]
    pub fn prepare_rename(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<
        impl Future<Output = Result<Option<(Range<usize>, String)>, String>> + Send + 'static + use<>,
    > {
        let (server, doc) = self.pick(path, offers_rename)?;
        let (version, position) = Self::position(&doc, offset);
        let prepares = matches!(
            server.capabilities()?.rename_provider,
            Some(OneOf::Right(o)) if o.prepare_provider == Some(true)
        );
        let name = server.name();
        let request = prepares.then(|| {
            server.request(
                "textDocument/prepareRename",
                json!({ "textDocument": { "uri": path_to_uri(path) }, "position": position }),
                Some(self.timeout),
            )
        });
        Some(async move {
            let answer = match request {
                Some(request) => match request.await {
                    Ok(value) => Some(value),
                    Err(e) if e == no_answer(&name) => return Err(e),
                    // A refusal: nothing here has a name to change.
                    Err(_) => return Ok(None),
                },
                None => None,
            };
            let doc = doc.lock().expect("document lock").clone();
            if doc.version() != version {
                return Ok(None);
            }
            Ok(convert::renamed(answer, &doc, offset))
        })
    }

    pub fn rename(
        &self,
        path: &Path,
        offset: usize,
        name: &str,
    ) -> Option<impl Future<Output = Result<Change, ChangeError>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, offers_rename)?;
        let (_, position) = Self::position(&doc, offset);
        let docs = self.docs.clone();
        let asked = snapshot(&docs);
        let request = server.request(
            "textDocument/rename",
            json!({ "textDocument": { "uri": path_to_uri(path) },
                    "position": position, "newName": name }),
            Some(self.timeout),
        );
        Some(async move {
            let value = request.await.map_err(ChangeError::Server)?;
            if value.is_null() {
                return Ok(Change::default());
            }
            convert::workspace_edit(value, &asked, &docs).map_err(ChangeError::Refused)
        })
    }

    /// The edits that format the file, or `range` of it, with this many
    /// spaces, or tabs. Cut down to what differs.
    pub fn format(
        &self,
        path: &Path,
        range: Option<Range<usize>>,
        (size, tabs): (usize, bool),
        timeout: Option<Duration>,
    ) -> Option<impl Future<Output = Result<Vec<Edit>, ChangeError>> + Send + 'static + use<>> {
        let has = match range {
            Some(_) => offers_format_selection,
            None => offers_format,
        };
        let (server, doc) = self.pick(path, has)?;
        let text = doc.lock().expect("document lock").clone();
        let mut params = json!({
            "textDocument": { "uri": path_to_uri(path) },
            "options": { "tabSize": size, "insertSpaces": !tabs }
        });
        let method = match range {
            Some(range) => {
                params["range"] = json!({ "start": text.position(range.start),
                                          "end": text.position(range.end) });
                "textDocument/rangeFormatting"
            }
            None => "textDocument/formatting",
        };
        let request = server.request(method, params, Some(timeout.unwrap_or(self.timeout)));
        let path = path.to_path_buf();
        Some(async move {
            let value = request.await.map_err(ChangeError::Server)?;
            if doc.lock().expect("document lock").version() != text.version() {
                return Err(ChangeError::Refused(Refused::Stale(path)));
            }
            if value.is_null() {
                return Ok(Vec::new());
            }
            let edits = serde_json::from_value(value)
                .ok()
                .and_then(|edits| convert::text_edits(edits, &text))
                .ok_or(ChangeError::Refused(Refused::Invalid))?;
            Ok(reduce(text.text(), edits))
        })
    }

    pub fn document_symbols(
        &self,
        path: &Path,
    ) -> Option<impl Future<Output = Result<Vec<Symbol>, String>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, |c| c.document_symbol_provider.is_some())?;
        let version = doc.lock().expect("document lock").version();
        let request = server.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": path_to_uri(path) } }),
            None,
        );
        Some(async move {
            let value = request.await?;
            let doc = doc.lock().expect("document lock").clone();
            if doc.version() != version || value.is_null() {
                return Ok(Vec::new());
            }
            let response: DocumentSymbolResponse =
                serde_json::from_value(value).map_err(|e| e.to_string())?;
            Ok(convert::document_symbols(response, &doc))
        })
    }

    /// The function at `offset`, or the one around it (`078` US3.1).
    /// `None`: no ready server lists calls. `Ok(None)`: no function there,
    /// or the text changed meanwhile.
    pub fn call_hierarchy(
        &self,
        path: &Path,
        offset: usize,
    ) -> Option<impl Future<Output = Result<Option<Call>, String>> + Send + 'static + use<>> {
        let (server, doc) = self.pick(path, offers_calls)?;
        let key = key(self.folder_of(path)?, &server.name());
        let text = doc.lock().expect("document lock").clone();
        let has_symbols = server.capabilities()?.document_symbol_provider.is_some();
        let (later, timeout) = (server.later(), Some(self.timeout));
        let uri = path_to_uri(path);
        let prepare = {
            let (uri, text) = (uri.clone(), text.clone());
            move |offset| json!({ "textDocument": { "uri": uri }, "position": text.position(offset) })
        };
        const PREPARE: &str = "textDocument/prepareCallHierarchy";
        let request = server.request(PREPARE, prepare(offset), timeout);
        let docs = self.docs.clone();
        let roots: Vec<PathBuf> = self.folders().map(Path::to_path_buf).collect();
        Some(async move {
            let changed = || doc.lock().expect("document lock").version() != text.version();
            let mut doc_of = |p: &Path| doc_for(&docs, p);
            let mut first = |value: Value| {
                let item = value.as_array()?.first()?.clone();
                let mut call = convert::call(item, Vec::new(), None, &key, &mut doc_of)?;
                call.at.read_only = !roots.iter().any(|r| call.at.path.starts_with(r));
                Some(call)
            };
            let answer = request.await?;
            if changed() {
                return Ok(None);
            }
            if let Some(call) = first(answer) {
                return Ok(Some(call));
            }
            // Servers answer for a name only: ask by the name of the
            // function around it.
            let symbols = json!({ "textDocument": { "uri": uri } });
            let Some(symbols) = has_symbols
                .then(|| later("textDocument/documentSymbol", symbols, timeout))
                .flatten()
            else {
                return Ok(None);
            };
            let symbols: Option<DocumentSymbolResponse> =
                serde_json::from_value(symbols.await?).map_err(|e| e.to_string())?;
            let symbols = symbols.map_or(Vec::new(), |s| convert::document_symbols(s, &text));
            let around = symbol_chain(&symbols, offset);
            let Some(function) = around.iter().rev().find(|s| s.kind == "fn") else {
                return Ok(None);
            };
            let name = function.selection.start;
            let Some(request) = (!changed())
                .then(|| later(PREPARE, prepare(name), timeout))
                .flatten()
            else {
                return Ok(None);
            };
            let answer = request.await?;
            Ok(if changed() { None } else { first(answer) })
        })
    }

    /// Who calls `call`, or what it calls. `None`: its server does not run.
    /// Reads the files named, so it belongs on a background thread.
    pub fn calls(
        &self,
        call: &Call,
        direction: Direction,
    ) -> Option<impl Future<Output = Result<Calls, String>> + Send + 'static + use<>> {
        let (server, _) = self.server(&call.server)?;
        let (method, function) = match direction {
            Direction::Callers => ("callHierarchy/incomingCalls", "from"),
            Direction::Called => ("callHierarchy/outgoingCalls", "to"),
        };
        let params = json!({ "item": call.raw.0 });
        let request = server.request(method, params, Some(self.timeout));
        let (docs, key) = (self.docs.clone(), call.server.clone());
        // What a function calls, it calls in its own file.
        let caller = (direction == Direction::Called).then(|| path_to_uri(&call.at.path));
        let roots: Vec<PathBuf> = self.folders().map(Path::to_path_buf).collect();
        Some(async move {
            let Value::Array(answers) = request.await? else {
                return Ok(Calls::default());
            };
            let more = answers.len() > calls::LIMIT;
            // Many calls are in one file.
            let mut read: HashMap<PathBuf, Option<Document>> = HashMap::new();
            let mut doc_of = |p: &Path| {
                read.entry(p.to_path_buf())
                    .or_insert_with(|| doc_for(&docs, p))
                    .clone()
            };
            let calls = answers.into_iter().take(calls::LIMIT).filter_map(|mut a| {
                let ranges = serde_json::from_value(a["fromRanges"].take()).ok()?;
                let item = a[function].take();
                let mut call = convert::call(item, ranges, caller.as_ref(), &key, &mut doc_of)?;
                for l in call.places.iter_mut().chain([&mut call.at]) {
                    l.read_only = !roots.iter().any(|r| l.path.starts_with(r));
                }
                Some(call)
            });
            Ok(Calls {
                calls: calls.collect(),
                more,
            })
        })
    }

    /// `workspace/symbol` on every ready server of the window, merged and
    /// deduplicated.
    pub fn workspace_symbols(
        &self,
        query: &str,
    ) -> impl Future<Output = Vec<WorkspaceSymbol>> + Send + 'static {
        let requests: Vec<Request> = self
            .all_slots()
            .filter_map(|(_, slot)| {
                let server = slot.server.as_ref()?;
                let caps = server.capabilities()?;
                let offered = match caps.workspace_symbol_provider? {
                    OneOf::Left(b) => b,
                    OneOf::Right(_) => true,
                };
                offered.then(|| {
                    server.request(
                        "workspace/symbol",
                        json!({ "query": query }),
                        Some(self.timeout),
                    )
                })
            })
            .collect();
        let docs = self.docs.clone();
        async move {
            let answers = futures::future::join_all(requests).await;
            let mut out: Vec<WorkspaceSymbol> = Vec::new();
            for value in answers.into_iter().flatten() {
                let Ok(response) = serde_json::from_value::<WorkspaceSymbolResponse>(value) else {
                    continue;
                };
                for symbol in convert::workspace_symbols(response, &mut |p| doc_for(&docs, p)) {
                    if !out.contains(&symbol) {
                        out.push(symbol);
                    }
                }
            }
            out
        }
    }
}

// A server may announce a feature as `false`.

fn offers_definition(caps: &ServerCapabilities) -> bool {
    !matches!(caps.definition_provider, None | Some(OneOf::Left(false)))
}

fn offers_references(caps: &ServerCapabilities) -> bool {
    !matches!(caps.references_provider, None | Some(OneOf::Left(false)))
}

fn offers_calls(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.call_hierarchy_provider,
        None | Some(CallHierarchyServerCapability::Simple(false))
    )
}

fn offers_code_action(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.code_action_provider,
        None | Some(CodeActionProviderCapability::Simple(false))
    )
}

fn offers_rename(caps: &ServerCapabilities) -> bool {
    !matches!(caps.rename_provider, None | Some(OneOf::Left(false)))
}

fn offers_format(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.document_formatting_provider,
        None | Some(OneOf::Left(false))
    )
}

fn offers_format_selection(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.document_range_formatting_provider,
        None | Some(OneOf::Left(false))
    )
}

fn offers_type_definition(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.type_definition_provider,
        None | Some(TypeDefinitionProviderCapability::Simple(false))
    )
}

fn offers_implementation(caps: &ServerCapabilities) -> bool {
    !matches!(
        caps.implementation_provider,
        None | Some(ImplementationProviderCapability::Simple(false))
    )
}

fn key(folder: &Path, server: &str) -> ServerKey {
    ServerKey {
        project_root: folder.to_path_buf(),
        server: server.to_owned(),
    }
}

/// The open documents as they are now.
pub(crate) fn snapshot(docs: &Docs) -> Snapshot {
    let docs = docs.lock().expect("docs lock");
    Snapshot {
        versions: docs
            .iter()
            .map(|(p, o)| (p.clone(), o.doc.lock().expect("document lock").version()))
            .collect(),
        at: SystemTime::now(),
    }
}

/// A copy of the open document `path`.
pub(crate) fn open_doc(docs: &Docs, path: &Path) -> Option<Document> {
    let docs = docs.lock().expect("docs lock");
    let open = docs.get(path)?;
    Some(open.doc.lock().expect("document lock").clone())
}

/// The open document's text, else the file's.
fn doc_for(docs: &Docs, path: &Path) -> Option<Document> {
    open_doc(docs, path).or_else(|| read_small(path).map(Document::new))
}

/// Why a server did not start.
#[derive(Debug)]
enum StartError {
    /// A catalogue server with no program and no path of its own: waits
    /// for an install (`053` FR-004).
    NotInstalled,
    Failed(String),
}

impl From<String> for StartError {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

/// After an installed copy starts: older copies go, and once a day a
/// newer release is installed in the background for the next start
/// (`019` US7 s4, `053` US2 s4).
fn update_later(
    package: Package,
    data_dir: PathBuf,
    running: String,
    allowed: bool,
    env: Vec<(OsString, OsString)>,
) {
    let now = std::time::SystemTime::now();
    if !install::begin_update(&data_dir, package, &running, allowed, now) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name(format!("coris-lsp-update-{}", package.name()))
        .spawn(move || {
            if install::installed(&data_dir, package).is_some_and(|(v, _)| v == running) {
                let _ = install::update(&data_dir, package, &running, &env);
            }
        });
}

/// Opens the pipes of `def` in `folder`: the fake, or the program found
/// (`019` FR-021). Nothing is downloaded here (`053` FR-004).
fn transport(
    def: &ServerDef,
    folder: &Path,
    env: &[(OsString, OsString)],
    data_dir: &Path,
    launcher: &Launcher,
    updates: bool,
) -> Result<Transport, StartError> {
    match launcher {
        #[cfg(any(test, feature = "test-support"))]
        Launcher::Fake(script) => crate::testing::serve_in_process(script(def))
            .map_err(|e| StartError::Failed(e.to_string())),
        #[cfg(any(test, feature = "test-support"))]
        Launcher::FakeInstalled(script) => {
            if let Some(package) = def.package()
                && install::installed(data_dir, package).is_none()
            {
                return Err(StartError::NotInstalled);
            }
            crate::testing::serve_in_process(script(def))
                .map_err(|e| StartError::Failed(e.to_string()))
        }
        Launcher::Process => {
            let (program, args, init_options) = match &def.program {
                Program::Declared { command, args } => {
                    let program = if Path::new(command).components().count() > 1 {
                        PathBuf::from(command)
                    } else {
                        install::find_on_path(command, env)
                            .ok_or_else(|| format!("{command} was not found"))?
                    };
                    let args = args.iter().map(OsString::from).collect::<Vec<_>>();
                    (program, args, None)
                }
                Program::BuiltIn { kind, path, args } => {
                    let launch = match install::launch(*kind, path.as_deref(), env, data_dir) {
                        Ok(launch) => launch,
                        Err(_) if path.is_none() => return Err(StartError::NotInstalled),
                        Err(missing) => return Err(missing.into()),
                    };
                    if let Some(version) = launch.version {
                        let (package, data) = (kind.package(), data_dir.to_path_buf());
                        update_later(package, data, version, updates, env.to_vec());
                    }
                    let mut all = launch.args;
                    all.extend(args.iter().map(OsString::from));
                    (launch.program, all, launch.init_options)
                }
            };
            let mut transport = spawn_process(&program, &args, folder, env).map_err(|e| {
                StartError::Failed(format!("{} could not start: {e}", program.display()))
            })?;
            transport.init_options = init_options;
            Ok(transport)
        }
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        // Each server's own drop stops it (FR-017).
        self.folders.clear();
    }
}
