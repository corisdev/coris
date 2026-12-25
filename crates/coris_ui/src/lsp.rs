//! Language servers in the window (`specs/019-lsp`): one [`Registry`] per
//! window, fed the folders' plans and the open buffers' text. The logic
//! lives in `coris_lsp`; this module only forwards.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use coris_lsp::change::{ApplyReply, Change, Refused};
use coris_lsp::defs::{ServerDef, languages};
use coris_lsp::diagnostics::{Diagnostic, Severity};
use coris_lsp::plan::{FolderPlan, FolderSwitch, plan};
use coris_lsp::{HoverBlock, Location};
use coris_lsp::{Launcher, LspEvent, Registry, ServerState, Standing};
use coris_project::references::{Asked, AskedKind, Place};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use futures::future::BoxFuture;
use futures::{FutureExt, StreamExt as _};
use gpui_kit::base::input::{
    CompletionProvider, DefinitionProvider, Diagnostic as ComponentDiagnostic, DiagnosticSeverity,
    HoverProvider,
};
use gpui_kit::component::input::{InlayHintProvider, Position, Rope, RopeExt as _};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, SharedString, Task, WeakEntity, Window,
};
use lsp_types::{Hover, InlayHint, InlayHintLabel, LocationLink};

use crate::Shell;
use crate::editor::DocId;
use crate::references::ReferencesPanel;

/// The palette commands per folder: id prefix and label.
const LSP_COMMANDS: [(&str, &str); 3] = [
    ("lsp.on", "turn on"),
    ("lsp.off", "turn off"),
    ("lsp.restart", "restart"),
];
const LSP_COMMAND_SEP: char = '\u{1f}';

/// What to do with the places a server answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Show {
    /// Open the only one, list several.
    Go,
    /// List them, also a single one.
    List,
    /// List them; asked from the References tab, which keeps the keys.
    Again,
}

/// A change a server asks for, and where to answer.
pub(crate) type AskedEdit = (Result<Change, Refused>, ApplyReply);

/// The window's language servers.
pub(crate) struct LspModel {
    pub(crate) registry: Registry,
    /// The folders whose servers the user turned on since they were opened
    /// here. Never saved: a folder opened again starts off.
    on: BTreeSet<PathBuf>,
    /// The login environment is read: plans may start servers (R13).
    ready: bool,
    /// The plans computed before then, applied once it is.
    waiting: Vec<FolderPlan>,
    /// The paths whose text the registry holds.
    pub(crate) open: BTreeSet<PathBuf>,
    /// The install offers this window shows (`053`).
    pub(crate) offers: crate::lsp_offer::Offers,
    /// Each folder's files per server, from the last look (the servers a
    /// folder would run, and its language).
    pub(crate) languages: BTreeMap<PathBuf, BTreeMap<String, usize>>,
    /// The diagnostics generation last pushed into each open path's tabs.
    pushed: BTreeMap<PathBuf, u64>,
    /// Each open path's symbols, for the path bar (US6), and the request
    /// that refreshes them.
    pub(crate) symbols: BTreeMap<PathBuf, Vec<coris_lsp::symbols::Symbol>>,
    symbol_tasks: BTreeMap<PathBuf, Task<()>>,
    /// The folder last switched on the Settings page, whose saved entry it
    /// shows (US9 s6).
    pub(crate) last_switched: Option<PathBuf>,
    /// What is installed, for the Settings page (`053` US4); read on a
    /// thread when the page opens and after each install or removal.
    pub(crate) installed: Vec<coris_lsp::install::Installed>,
    /// Where a change goes that a server asks for: to the command the user
    /// picked, while it runs (`075` R4). Not taken, it is refused.
    pub(crate) edits: Option<UnboundedSender<AskedEdit>>,
    /// When the folders were last looked through for changed files, before a
    /// rename (`075` R1).
    pub(crate) walked: SystemTime,
    /// Logs shown in tabs: the server, its file and the text last written.
    logs: Vec<(coris_lsp::ServerKey, PathBuf, String)>,
}

impl LspModel {
    /// A model whose servers start through `launcher`, and its event pump.
    pub(crate) fn new(launcher: Launcher, ready: bool, cx: &mut App) -> Entity<Self> {
        let data_dir = crate::lsp_offer::installs(cx).installer.data_dir();
        let mut registry = Registry::new(Vec::new(), data_dir, launcher);
        let events = registry
            .take_events()
            .expect("a new registry has its events");
        let model = cx.new(|_| Self {
            registry,
            on: BTreeSet::new(),
            ready,
            waiting: Vec::new(),
            open: BTreeSet::new(),
            offers: BTreeMap::new(),
            languages: BTreeMap::new(),
            edits: None,
            walked: SystemTime::now(),
            logs: Vec::new(),
            pushed: BTreeMap::new(),
            symbols: BTreeMap::new(),
            symbol_tasks: BTreeMap::new(),
            last_switched: None,
            installed: Vec::new(),
        });
        pump(&model, events, cx);
        model
    }

    /// The login environment arrived: servers may start now.
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn set_env(&mut self, env: Vec<(std::ffi::OsString, std::ffi::OsString)>) {
        self.registry.set_env(env);
        self.ready = true;
        for plan in std::mem::take(&mut self.waiting) {
            self.registry.apply(plan);
        }
    }

    fn apply(&mut self, plans: Vec<FolderPlan>) {
        let roots: BTreeSet<PathBuf> = plans.iter().map(|p| p.folder.clone()).collect();
        let gone: Vec<PathBuf> = self
            .registry
            .folders()
            .filter(|f| !roots.contains(*f))
            .map(Path::to_path_buf)
            .collect();
        for folder in gone {
            self.registry.remove_folder(&folder);
        }
        self.registry.keep_folders(|f| roots.contains(f));
        if !self.ready {
            self.waiting = plans;
            return;
        }
        for plan in plans {
            if self.registry.plan(&plan.folder) != Some(&plan) {
                self.registry.apply(plan);
            }
        }
    }

    /// The plan of `folder`, applied or waiting.
    pub(crate) fn plan(&self, folder: &Path) -> Option<&FolderPlan> {
        self.registry
            .plan(folder)
            .or_else(|| self.waiting.iter().find(|p| p.folder == folder))
    }

    /// The servers `folder` runs or would run once on: enabled, with files
    /// of theirs in the folder (or running); every enabled one until the
    /// folder was looked at.
    pub(crate) fn shown_servers(&self, folder: &Path) -> Vec<(ServerDef, ServerState)> {
        let Some(plan) = self.plan(folder) else {
            return Vec::new();
        };
        let langs = self.languages.get(folder);
        plan.servers
            .iter()
            .filter(|p| p.enabled)
            .map(|p| {
                let key = coris_lsp::ServerKey {
                    project_root: folder.to_path_buf(),
                    server: p.def.name.clone(),
                };
                (p.def.clone(), self.registry.state(&key))
            })
            .filter(|(def, state)| {
                langs.is_none_or(|l| l.contains_key(&def.name)) || *state != ServerState::Off
            })
            .collect()
    }

    /// The language of the server with the most files in `folder`.
    pub(crate) fn language(&self, folder: &Path) -> Option<String> {
        let langs = self.languages.get(folder)?;
        let (name, _) = langs.iter().max_by_key(|(_, n)| **n)?;
        let plan = self.plan(folder)?;
        Some(plan.server(name)?.def.language.clone())
    }

    /// Rewrites the log files shown in tabs whose server logged more; the
    /// tab follows as any file changed on disk.
    fn write_logs(&mut self) {
        for (key, path, written) in &mut self.logs {
            let text = self.registry.log(key).join("\n");
            if text.is_empty() || *written == text {
                continue;
            }
            if std::fs::write(&*path, &text).is_ok() {
                *written = text;
            }
        }
    }

    /// Brings the servers' copy of an open file to `text`.
    pub(crate) fn tell(&mut self, path: &Path, text: &str) {
        if self.open.contains(path) {
            self.registry.sync(path, text);
        }
    }

    /// Brings the registry to the open buffers: new paths opened, closed
    /// ones closed, and each text sent if it changed. Returns the paths
    /// opened.
    fn sync(&mut self, texts: Vec<(PathBuf, String)>) -> Vec<PathBuf> {
        let mut opened = Vec::new();
        let now: BTreeSet<PathBuf> = texts.iter().map(|(p, _)| p.clone()).collect();
        for gone in self.open.difference(&now).cloned().collect::<Vec<_>>() {
            self.registry.close(&gone);
            self.open.remove(&gone);
            self.pushed.remove(&gone);
        }
        for (path, text) in texts {
            if self.open.insert(path.clone()) {
                self.registry.open(&path, &text);
                opened.push(path);
            } else {
                self.registry.sync(&path, &text);
            }
        }
        opened
    }
}

/// The component's diagnostic for one of Coris's: positions in characters
/// from the byte range over `text`.
fn component_diagnostic(item: &Diagnostic, text: &str) -> ComponentDiagnostic {
    let start = Position::new(item.line.saturating_sub(1), item.column.saturating_sub(1));
    let end_offset = item.range.end.min(text.len());
    let start_offset = item.range.start.min(end_offset);
    let span = text.get(start_offset..end_offset).unwrap_or("");
    let end = match span.rfind('\n') {
        Some(at) => Position::new(
            start.line + span.matches('\n').count() as u32,
            span[at + 1..].chars().count() as u32,
        ),
        None => Position::new(start.line, start.character + span.chars().count() as u32),
    };
    let mut diagnostic = ComponentDiagnostic::new(start..end, item.message.clone()).with_severity(
        match item.severity {
            Severity::Error => DiagnosticSeverity::Error,
            Severity::Warning => DiagnosticSeverity::Warning,
            Severity::Information => DiagnosticSeverity::Info,
            Severity::Hint => DiagnosticSeverity::Hint,
        },
    );
    if let Some(source) = &item.source {
        diagnostic = diagnostic.with_source(source.clone());
    }
    if let Some(code) = &item.code {
        diagnostic = diagnostic.with_code(code.clone());
    }
    diagnostic
}

/// The longest end-of-line message, in characters, before "…".
const HINT_CHARS: usize = 120;

/// What the end of a line says of its worst problem (US2.2): the message and
/// the server's name.
fn hint_label(item: &Diagnostic) -> String {
    let mut label: String = item.message.lines().next().unwrap_or("").to_owned();
    if let Some(source) = &item.source {
        label = format!("{label}  {source}");
    }
    if label.chars().count() > HINT_CHARS {
        label = label.chars().take(HINT_CHARS).collect::<String>() + "\u{2026}";
    }
    label
}

/// [`hint_label`] of the zero-based `row`, when it has a problem.
pub(crate) fn line_message(registry: &Registry, path: &Path, row: usize) -> Option<String> {
    let mut found = registry.diagnostics(path);
    found.retain(|d| d.line.saturating_sub(1) as usize == row);
    found.iter().min_by_key(|d| d.severity).map(hint_label)
}

/// [`hint_label`] of each line, after its end.
struct ProblemHints {
    lsp: WeakEntity<LspModel>,
    path: PathBuf,
}

impl InlayHintProvider for ProblemHints {
    fn inlay_hints(
        &self,
        text: &Rope,
        _: std::ops::Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<Vec<InlayHint>>> {
        let Some(lsp) = self.lsp.upgrade() else {
            return Task::ready(Ok(Vec::new()));
        };
        let mut worst: BTreeMap<usize, Diagnostic> = BTreeMap::new();
        for item in lsp.read(cx).registry.diagnostics(&self.path) {
            let row = item.line.saturating_sub(1) as usize;
            if worst.get(&row).is_none_or(|w| item.severity < w.severity) {
                worst.insert(row, item);
            }
        }
        let hints = worst
            .into_iter()
            .filter(|(row, _)| *row < text.lines_len())
            .map(|(row, item)| InlayHint {
                position: text.offset_to_position(text.line_end_offset(row)),
                label: InlayHintLabel::String(hint_label(&item)),
                kind: None,
                text_edits: None,
                tooltip: None,
                padding_left: Some(true),
                padding_right: None,
                data: None,
            })
            .collect();
        Task::ready(Ok(hints))
    }
}

/// Tells the shell that the mouse rests on a place, or that the user asked
/// for its hover (US4). The card is Coris's own (`075` R9), so the component
/// gets no answer.
struct HoverDocs {
    shell: WeakEntity<Shell>,
    doc: DocId,
}

/// The problems at `offset`, as the registry lists them.
pub(crate) fn problems_at(registry: &Registry, path: &Path, offset: usize) -> Vec<Diagnostic> {
    let mut found = registry.diagnostics(path);
    found.retain(|d| d.range.start <= offset && offset <= d.range.end);
    found
}

/// A server's hover text, each part as Markdown; code without a language is
/// taken for `language`.
pub(crate) fn hover_markdown(blocks: Vec<HoverBlock>, language: &str) -> Vec<String> {
    let parts = blocks.into_iter().map(|block| match block {
        HoverBlock::Markdown(text) => text,
        HoverBlock::Code {
            language: lang,
            text,
        } => {
            let lang = if lang.is_empty() { language } else { &lang };
            format!("```{lang}\n{}\n```", text.trim_end())
        }
    });
    parts.collect()
}

impl HoverProvider for HoverDocs {
    fn hover(
        &self,
        _: &Rope,
        offset: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<Option<Hover>>> {
        let (shell, id) = (self.shell.clone(), self.doc);
        // The component calls this while it updates the editor's state.
        window.defer(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| {
                    // Past the end of a line the component names its last
                    // place; asked by key, the place is the cursor.
                    let doc = shell.editors.read(cx).doc(id);
                    let asked = doc.is_some_and(|d| d.state.read(cx).cursor() == offset);
                    if asked || shell.on_text(id, offset, window.mouse_position(), cx) {
                        shell.show_hover_card(id, offset, window, cx);
                    }
                })
                .ok();
        });
        Task::ready(Ok(None))
    }
}

/// How long after the last edit the symbols are asked again (US6 s3).
const SYMBOLS_DELAY: Duration = Duration::from_millis(500);

/// Tells the shell when a character that opens the completion list was typed
/// (`075` R13). The list is Coris's own, so the component gets no items.
struct Typed {
    lsp: WeakEntity<LspModel>,
    shell: WeakEntity<Shell>,
    doc: DocId,
    path: PathBuf,
    typed: Rc<std::cell::Cell<bool>>,
}

impl CompletionProvider for Typed {
    fn completions(
        &self,
        _: &Rope,
        _: usize,
        _: lsp_types::CompletionContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<lsp_types::CompletionResponse>> {
        let (shell, id) = (self.shell.clone(), self.doc);
        // The component calls this while it updates the editor's state.
        window.defer(cx, move |window, cx| {
            shell
                .update(cx, |shell, cx| shell.complete(id, window, cx))
                .ok();
        });
        Task::ready(Ok(lsp_types::CompletionResponse::Array(Vec::new())))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, cx: &mut App) -> bool {
        let Some(lsp) = self.lsp.upgrade() else {
            return false;
        };
        let opens = new_text
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
            || lsp
                .read(cx)
                .registry
                .completion_triggers(&self.path)
                .iter()
                .any(|t| t == new_text);
        self.typed.set(opens);
        let triggers = lsp.read(cx).registry.signature_triggers(&self.path);
        if triggers.iter().any(|t| new_text.ends_with(t)) {
            let (shell, id) = (self.shell.clone(), self.doc);
            cx.defer(move |cx| {
                shell.update(cx, |shell, cx| shell.hint_later(id, cx)).ok();
            });
        }
        opens
    }
}

/// The question `kind` about the word at `offset` of the file at `path`.
pub(crate) fn asked_at(kind: AskedKind, path: &Path, text: &str, offset: usize) -> Asked {
    let before = &text[..offset.min(text.len())];
    let line = before.rsplit('\n').next().unwrap_or_default();
    Asked {
        kind,
        name: text[word_at(text, offset)].to_owned(),
        path: path.to_path_buf(),
        line: before.matches('\n').count() as u32,
        column: line.chars().count() as u32,
    }
}

/// The word around `offset`: letters, digits and `_`.
pub(crate) fn word_at(text: &str, offset: usize) -> std::ops::Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let offset = offset.min(text.len());
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    start..end
}

/// A `file:` URI for the component's links; only `show_document` reads
/// it, and it goes by the answer kept beside it.
fn file_uri(path: &Path) -> Option<lsp_types::Uri> {
    let path = path
        .to_string_lossy()
        .replace('\\', "/")
        .replace(' ', "%20");
    let path = if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    };
    format!("file://{path}").parse().ok()
}

/// The last question of [`Definitions`] and its whole answer.
type LastAnswer = Rc<std::cell::RefCell<Option<(Asked, Vec<Location>)>>>;

/// Cmd/Ctrl hover and click (US5 s2): the component underlines the word
/// when there is an answer; the click goes through `show_document`, which
/// reads the whole answer kept here.
struct Definitions {
    lsp: WeakEntity<LspModel>,
    path: PathBuf,
    last: LastAnswer,
}

impl DefinitionProvider for Definitions {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<Vec<LocationLink>>> {
        let Some(request) = self
            .lsp
            .upgrade()
            .and_then(|lsp| lsp.read(cx).registry.definition(&self.path, offset))
        else {
            return Task::ready(Ok(Vec::new()));
        };
        let value = text.to_string();
        let word = word_at(&value, offset);
        let asked = asked_at(AskedKind::Definitions, &self.path, &value, offset);
        let origin = lsp_types::Range::new(
            text.offset_to_position(word.start),
            text.offset_to_position(word.end),
        );
        let last = self.last.clone();
        cx.spawn(async move |_| {
            let found = request.await.unwrap_or_default();
            let links = found
                .iter()
                .filter_map(|l| {
                    let uri = file_uri(&l.path)?;
                    let at = Position::new(l.line.saturating_sub(1), l.column.saturating_sub(1));
                    Some(LocationLink {
                        origin_selection_range: Some(origin),
                        target_uri: uri,
                        target_range: lsp_types::Range::new(at, at),
                        target_selection_range: lsp_types::Range::new(at, at),
                    })
                })
                .collect();
            *last.borrow_mut() = Some((asked, found));
            Ok(links)
        })
    }
}

/// Folds the servers' events into the model on the foreground, a batch per
/// wake-up.
fn pump(model: &Entity<LspModel>, mut events: UnboundedReceiver<LspEvent>, cx: &mut App) {
    let model = model.downgrade();
    cx.spawn(async move |cx| {
        while let Some(first) = events.next().await {
            let mut batch = vec![first];
            while let Ok(event) = events.try_recv() {
                batch.push(event);
            }
            let alive = model.update(cx, |model, cx| {
                let mut redraw = false;
                for event in batch {
                    if let LspEvent::ApplyEdit { change, reply, .. } = event {
                        if let Some(edits) = &model.edits {
                            edits.unbounded_send((change, reply)).ok();
                        }
                        continue;
                    }
                    redraw |= model.registry.handle(event);
                }
                if redraw {
                    model.write_logs();
                    cx.notify();
                }
                redraw
            });
            match alive {
                Err(_) => break,
                // A burst of publishes rebuilds the views at most every
                // 50 ms (US3): the rest wait and go in one batch.
                Ok(true) => {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await
                }
                Ok(false) => {}
            }
        }
    })
    .detach();
}

impl Shell {
    /// The window's model: real programs, started once the login
    /// environment is read off the foreground.
    pub(crate) fn init_lsp(cx: &mut Context<Self>) -> Entity<LspModel> {
        let model = LspModel::new(Launcher::Process, false, cx);
        cx.observe(&model, Self::lsp_changed).detach();
        #[cfg(not(test))]
        {
            let task = cx
                .background_executor()
                .spawn(async { coris_terminal::login_environment().to_vec() });
            let weak = model.downgrade();
            cx.spawn(async move |_, cx| {
                let env = task.await;
                weak.update(cx, |model, cx| {
                    // Installs and their checks find Node.js and Go on
                    // the same PATH as the servers.
                    crate::lsp_offer::installs(cx)
                        .installer
                        .set_env(env.clone());
                    model.set_env(env);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        model
    }

    /// Every available folder's plan from its switch, settings and trust,
    /// after a change to one of them or to the folders (FR-001, FR-026).
    pub(crate) fn refresh_lsp(&mut self, cx: &mut Context<Self>) {
        let folders = &self.workspace.projects;
        self.lsp.update(cx, |lsp, _| {
            lsp.on
                .retain(|root| folders.iter().any(|p| p.root == *root))
        });
        let on = &self.lsp.read(cx).on;
        let plans: Vec<FolderPlan> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| {
                let settings = self.settings.resolve(Some(&p.root)).lsp;
                let trusted = self.state.is_trusted(&p.root).unwrap_or(false);
                plan(&p.root, &settings, on.contains(&p.root), trusted)
            })
            .collect();
        self.lsp.update(cx, |lsp, cx| {
            lsp.apply(plans);
            cx.notify();
        });
        self.lsp_sync_docs(cx);
        // A folder that is on starts its languages' servers once they are
        // known, without waiting for a file to open.
        self.lsp_scan_languages(cx);
    }

    /// Looks again, off the foreground, at which servers each folder's
    /// files need (the menu and the warning list them).
    pub(crate) fn lsp_scan_languages(&mut self, cx: &mut Context<Self>) {
        let folders: Vec<(PathBuf, Vec<ServerDef>)> = {
            let lsp = self.lsp.read(cx);
            self.workspace
                .projects
                .iter()
                .filter(|p| p.available)
                .filter_map(|p| {
                    let defs = lsp.plan(&p.root)?.servers.iter().map(|s| s.def.clone());
                    Some((p.root.clone(), defs.collect()))
                })
                .collect()
        };
        let task = cx.background_spawn(async move {
            folders
                .into_iter()
                .map(|(root, defs)| {
                    let langs = languages(&root, &defs);
                    (root, langs)
                })
                .collect::<Vec<_>>()
        });
        let lsp = self.lsp.downgrade();
        cx.spawn(async move |this, cx| {
            let found = task.await;
            lsp.update(cx, |lsp, cx| {
                // A folder that is on starts the servers of its languages.
                for (root, langs) in &found {
                    let servers = langs.keys().cloned().collect();
                    lsp.registry.set_languages(root, servers);
                }
                lsp.languages.extend(found);
                cx.notify();
            })
            .ok();
            // The menu's rows need to know which of them are installed.
            this.update(cx, |this, cx| this.lsp_check_folder_packages(cx))
                .ok();
        })
        .detach();
    }

    /// Another workspace opens: its folders start off, also those the last
    /// one had.
    pub(crate) fn lsp_forget_switches(&mut self, cx: &mut Context<Self>) {
        self.lsp.update(cx, |lsp, _| lsp.on.clear());
    }

    /// The folder's switch, in one place for the menu, the PROBLEMS panel,
    /// Settings and the palette (US1.2, FR-026), until the folder is closed:
    /// nothing is saved. On comes after the warning and trusting the folder
    /// when it is not trusted.
    pub(crate) fn set_lsp_enabled(
        &mut self,
        root: PathBuf,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let trusted = self.state.is_trusted(&root).unwrap_or(false);
        if !on || trusted {
            self.lsp.update(cx, |lsp, _| {
                if on {
                    lsp.on.insert(root);
                } else {
                    lsp.on.remove(&root);
                }
            });
            self.refresh_lsp(cx);
            cx.notify();
            return;
        }
        let name = self
            .workspace
            .projects
            .iter()
            .find(|p| p.root == root)
            .map_or_else(|| root.display().to_string(), |p| p.name.clone());
        let programs: Vec<String> = self
            .lsp
            .read(cx)
            .shown_servers(&root)
            .iter()
            .map(|(def, _)| def.command_line())
            .collect();
        let programs: Vec<SharedString> = if programs.is_empty() {
            Vec::new()
        } else {
            vec![programs.join(", ").into()]
        };
        let shell = cx.entity().downgrade();
        crate::dialog::trust_lsp(
            &name,
            programs,
            Rc::new(move |window, cx| {
                let root = root.clone();
                shell
                    .update(cx, |this, cx| {
                        this.lsp.update(cx, |lsp, _| lsp.on.insert(root.clone()));
                        this.set_folder_trust(root.clone(), true, window, cx);
                    })
                    .ok();
            }),
            window,
            cx,
        );
    }

    /// View Logs: the server's stderr and protocol log in a read-only tab
    /// "<server> (<folder>) log", following new lines (US1.13).
    pub(crate) fn open_lsp_log(
        &mut self,
        key: coris_lsp::ServerKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self
            .workspace
            .projects
            .iter()
            .find(|p| p.root == key.project_root)
            .map_or_else(|| "folder".to_owned(), |p| p.name.clone());
        let dir = std::env::temp_dir().join("coris-lsp-logs");
        let path = dir.join(format!("{} ({folder}) log", key.server));
        let text = self.lsp.read(cx).registry.log(&key).join("\n");
        let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &text));
        if let Err(e) = written {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not show the log: {e}")),
                window,
                cx,
            );
            return;
        }
        self.lsp.update(cx, |lsp, _| {
            lsp.logs.retain(|(k, _, _)| *k != key);
            lsp.logs.push((key, path.clone(), text));
        });
        self.open_file(path.clone(), window, cx);
        let editors = self.editors.read(cx);
        if let Some(state) = editors
            .find(&path)
            .and_then(|id| editors.doc(id))
            .map(|d| d.state.clone())
        {
            state.update(cx, |state, cx| state.set_readonly(true, cx));
        }
    }

    /// "Language Server Settings…": Settings at Language servers.
    pub(crate) fn open_lsp_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings(cx);
        self.settings_section = crate::settings_view::SettingsSection::LanguageServers;
        self.lsp_read_inventory(cx);
        cx.notify();
    }

    /// The palette's "Language servers: turn on / turn off / restart for
    /// <folder>" per folder (US1.2, US1.9): id and title.
    pub(crate) fn lsp_commands(&self) -> Vec<(String, String)> {
        let mut commands = Vec::new();
        for p in self.workspace.projects.iter().filter(|p| p.available) {
            let root = p.root.to_string_lossy();
            for (verb, label) in LSP_COMMANDS {
                commands.push((
                    format!("{verb}{LSP_COMMAND_SEP}{root}"),
                    format!("Language servers: {label} for {}", p.name),
                ));
            }
        }
        commands
    }

    /// Runs a command of [`Self::lsp_commands`]; false for another id.
    pub(crate) fn run_lsp_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((verb, root)) = id.split_once(LSP_COMMAND_SEP) else {
            return false;
        };
        let root = PathBuf::from(root);
        match verb {
            "lsp.on" => self.set_lsp_enabled(root, true, window, cx),
            "lsp.off" => self.set_lsp_enabled(root, false, window, cx),
            "lsp.restart" => self.lsp.update(cx, |lsp, cx| {
                lsp.registry.restart_folder(&root);
                cx.notify();
            }),
            _ => return false,
        }
        true
    }

    /// F8 / Shift F8: the cursor to the start of the next or previous
    /// problem of the active file, wrapping at the ends (US2.3).
    pub(crate) fn go_to_problem(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_doc() else { return };
        let Some((path, state)) = self
            .editors
            .read(cx)
            .doc(id)
            .map(|d| (d.path.clone(), d.state.clone()))
        else {
            return;
        };
        let mut starts: Vec<(u32, u32)> = self
            .lsp
            .read(cx)
            .registry
            .diagnostics(&path)
            .iter()
            .map(|d| (d.line.saturating_sub(1), d.column.saturating_sub(1)))
            .collect();
        starts.sort_unstable();
        starts.dedup();
        let cursor = state.read(cx).cursor_position();
        let at = (cursor.line, cursor.character);
        let target = if forward {
            starts.iter().find(|s| **s > at).or(starts.first())
        } else {
            starts.iter().rev().find(|s| **s < at).or(starts.last())
        };
        if let Some(&(line, character)) = target {
            state.update(cx, |state, cx| {
                state.set_cursor_position(Position::new(line, character), window, cx)
            });
        }
    }

    /// F12, Shift F12 and the like, at the cursor of the active file
    /// (US5 s1, s3, s4, s7, `084` US3).
    pub(crate) fn lsp_go_to(
        &mut self,
        kind: AskedKind,
        show: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_doc() else { return };
        let Some((path, state)) = self
            .editors
            .read(cx)
            .doc(id)
            .map(|d| (d.path.clone(), d.state.clone()))
        else {
            return;
        };
        let state = state.read(cx);
        let (text, offset) = (state.value(), state.cursor());
        let asked = asked_at(kind, &path, &text, offset);
        self.lsp_ask(asked, offset, show, window, cx);
    }

    /// Asks the servers of the file `asked` names at `offset` of its text,
    /// and shows the answer.
    pub(crate) fn lsp_ask(
        &mut self,
        asked: Asked,
        offset: usize,
        show: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(asked.kind, AskedKind::Callers | AskedKind::Called) {
            self.end_diff_question(&asked.path, false, cx);
            return self.lsp_ask_calls(asked, offset, show, window, cx);
        }
        let Some(request) = self.lsp_places_of(&asked, offset, cx) else {
            let registry = &self.lsp.read(cx).registry;
            if registry.has_server(&asked.path) {
                let text = "The language server does not offer this";
                crate::toast::show(crate::toast::Toast::note(text), window, cx);
            } else {
                self.lsp_show_locations(asked, Vec::new(), show, window, cx);
            }
            return;
        };
        let asking = cx.spawn_in(window, async move |this, cx| {
            let found = request.await.unwrap_or_default();
            this.update_in(cx, |this, window, cx| {
                this.lsp_show_locations(asked, found, show, window, cx)
            })
            .ok();
        });
        self.references.update(cx, |r, _| r.asking = Some(asking));
    }

    /// The request for the places of `asked`, from `offset` of its file; none
    /// when no server offers it.
    pub(crate) fn lsp_places_of(
        &self,
        asked: &Asked,
        offset: usize,
        cx: &App,
    ) -> Option<BoxFuture<'static, Result<Vec<Location>, String>>> {
        let registry = &self.lsp.read(cx).registry;
        match asked.kind {
            AskedKind::References => registry
                .references(&asked.path, offset)
                .map(FutureExt::boxed),
            AskedKind::Definitions => registry
                .definition(&asked.path, offset)
                .map(FutureExt::boxed),
            AskedKind::TypeDefinitions => registry
                .type_definition(&asked.path, offset)
                .map(FutureExt::boxed),
            AskedKind::Implementations => registry
                .implementation(&asked.path, offset)
                .map(FutureExt::boxed),
            AskedKind::Callers | AskedKind::Called => None,
        }
    }

    pub(crate) fn say_none_found(&self, asked: &Asked, window: &mut Window, cx: &mut App) {
        let what = match asked.kind {
            AskedKind::References => "references",
            AskedKind::Definitions => "definition",
            AskedKind::TypeDefinitions => "type definition",
            AskedKind::Implementations => "implementations",
            AskedKind::Callers => "callers",
            AskedKind::Called => "calls",
        };
        let text = format!("No {what} found for {}", asked.name);
        crate::toast::show(crate::toast::Toast::note(text), window, cx);
    }

    /// Opens the only place or lists them in the References tab, as `show`
    /// says; none says so (US5 s1, s3, s4, s7).
    pub(crate) fn lsp_show_locations(
        &mut self,
        asked: Asked,
        found: Vec<Location>,
        show: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if found.is_empty() {
            self.say_none_found(&asked, window, cx);
            return;
        }
        if show == Show::Go && found.len() == 1 {
            self.open_location(&asked.path, &found[0], window, cx);
            return;
        }
        let places = self.lsp_places(found, cx);
        self.lsp_show_list(&asked.clone(), show, window, cx, |r, cx| {
            r.show(asked, places, cx)
        });
    }

    /// `found` as places of the References tab.
    pub(crate) fn lsp_places(&self, found: Vec<Location>, cx: &App) -> Vec<Place> {
        let registry = &self.lsp.read(cx).registry;
        found
            .into_iter()
            .map(|l| {
                let root = registry
                    .folder_of(&l.path)
                    .filter(|r| l.path.starts_with(r))
                    .map(Path::to_path_buf)
                    .or_else(|| l.path.parent().map(Path::to_path_buf))
                    .unwrap_or_default();
                let column = l.column.saturating_sub(1);
                let start = crate::editor::offset_of(&l.text, 0, column);
                // A range over several lines is marked to the line's end.
                let end = Some(start + l.range.len())
                    .filter(|end| l.text.is_char_boundary(*end))
                    .unwrap_or(l.text.len());
                Place {
                    folder: crate::tasks_panel::folder_name(self, &root),
                    rel: l.path.strip_prefix(&root).unwrap_or(&l.path).to_path_buf(),
                    root,
                    line: l.line.saturating_sub(1),
                    column,
                    text: l.text,
                    hit: start..end,
                    read_only: l.read_only,
                }
            })
            .collect()
    }

    /// Puts a new list in the References tab with `put`.
    pub(crate) fn lsp_show_list(
        &mut self,
        asked: &Asked,
        show: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
        put: impl FnOnce(&mut ReferencesPanel, &mut Context<ReferencesPanel>),
    ) {
        // The list takes the keys, unless the user went on meanwhile.
        let waiting = self.active_doc().is_some_and(|id| {
            let editors = self.editors.read(cx);
            let doc = editors.doc(id).filter(|d| d.path == asked.path);
            doc.is_some_and(|d| {
                let state = d.state.read(cx);
                let at = state.cursor_position();
                state.focus_handle(cx).is_focused(window)
                    && (at.line, at.character) == (asked.line, asked.column)
            })
        });
        self.editors
            .update(cx, |editors, cx| editors.clear_matches(true, cx));
        self.show_right(crate::RightTab::References, cx);
        self.step_references = true;
        let focus = self.references.update(cx, |r, cx| {
            put(r, cx);
            r.focus.clone()
        });
        if show == Show::Again || waiting {
            window.focus(&focus, cx);
        }
    }

    /// Show Call Hierarchy: the function at `offset`, or around it, with its
    /// callers or what it calls (`078` US3).
    fn lsp_ask_calls(
        &mut self,
        asked: Asked,
        offset: usize,
        show: Show,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let registry = &self.lsp.read(cx).registry;
        let version = registry.version(&asked.path);
        let Some(request) = registry.call_hierarchy(&asked.path, offset) else {
            let why = self.lsp_calls_refused(&asked.path, cx);
            self.end_diff_question(&asked.path, true, cx);
            return self.note_at_cursor(why, cx);
        };
        let request = cx.background_executor().spawn(request);
        let asking = cx.spawn_in(window, async move |this, cx| {
            let found = request.await;
            this.update_in(cx, |this, window, cx| {
                // An answer about a text that has changed is none (`019` FR-016).
                let now = this.lsp.read(cx).registry.version(&asked.path);
                this.end_diff_question(&asked.path, true, cx);
                if now != version {
                    return;
                }
                let root = match found {
                    Ok(Some(root)) => root,
                    Ok(None) => return this.note_at_cursor("No function here", cx),
                    Err(e) => return crate::toast::show(crate::toast::Toast::error(e), window, cx),
                };
                let mut named = asked.clone();
                // Refresh asks where its name is, not where the cursor was.
                if root.at.path == asked.path {
                    named.name = root.name.clone();
                    named.line = root.at.line.saturating_sub(1);
                    named.column = root.at.column.saturating_sub(1);
                }
                let folder = this.lsp_folder_name(&root.at.path, cx);
                this.lsp_show_list(&asked, show, window, cx, |r, cx| {
                    r.show_calls(named, root, folder, cx)
                });
            })
            .ok();
        });
        self.references.update(cx, |r, _| r.asking = Some(asking));
    }

    /// Why nobody can say who calls a function of `path`.
    fn lsp_calls_refused(&self, path: &Path, cx: &App) -> String {
        let standing = self.lsp.read(cx).registry.standing(path);
        let reason = standing.reason(&self.lsp_folder_name(path, cx));
        reason.unwrap_or_else(|| match standing {
            Standing::Ready(servers) => format!("{} cannot list callers", servers[0]),
            _ => String::new(),
        })
    }

    /// The name of the folder of `path`: the workspace's, else the one it is
    /// in.
    pub(crate) fn lsp_folder_name(&self, path: &Path, cx: &App) -> String {
        let registry = &self.lsp.read(cx).registry;
        let folder = registry.folder_of(path).filter(|f| path.starts_with(f));
        let folder = folder.or(path.parent()).unwrap_or(path);
        crate::tasks_panel::folder_name(self, folder)
    }

    /// The server of the file `from` serves `path` too, which is outside
    /// every folder.
    pub(crate) fn lsp_adopt(&mut self, from: &Path, path: &Path, cx: &mut Context<Self>) {
        let registry = &self.lsp.read(cx).registry;
        if let Some(folder) = registry.folder_of(from).map(Path::to_path_buf) {
            self.lsp
                .update(cx, |lsp, _| lsp.registry.adopt(path, &folder));
        }
    }

    /// Opens a definition with the cursor on it, read only outside every
    /// folder, and records the jump (US5 s1, s5, s6).
    pub(crate) fn open_location(
        &mut self,
        from: &Path,
        place: &Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav_sync(cx);
        if place.read_only {
            self.lsp_adopt(from, &place.path, cx);
        }
        let is_other_file = self.active_path(cx).as_ref() != Some(&place.path);
        self.open_file(place.path.clone(), window, cx);
        let Some(id) = self.active_doc().filter(|id| {
            self.editors
                .read(cx)
                .doc(*id)
                .is_some_and(|d| d.path == place.path)
        }) else {
            return;
        };
        if place.read_only {
            self.editors
                .update(cx, |editors, cx| editors.set_read_only(id, cx));
        }
        if let Some(state) = self.editors.read(cx).doc(id).map(|d| d.state.clone()) {
            let at = Position::new(place.line.saturating_sub(1), place.column.saturating_sub(1));
            state.update(cx, |state, cx| {
                state.set_cursor_position(at, window, cx);
                state.focus(window, cx);
            });
        }
        // Another file is a place already, at the line it opened with.
        if is_other_file {
            self.nav_sync(cx);
        } else {
            self.record_place(cx);
        }
    }

    /// The folder the problems are counted and listed for: the active
    /// file's, or the worktree of a task that reported some of it, else the
    /// first folder (US2.5, US3, `076`). A click on a run's number shows
    /// those of the run until another file is active.
    pub(crate) fn problems_folder(&self, cx: &App) -> Option<PathBuf> {
        let doc = self.active_doc();
        if let Some((root, _)) = (self.problems.as_ref())
            .and_then(|p| p.of_run.as_ref())
            .filter(|(_, at)| *at == doc)
        {
            return Some(root.clone());
        }
        let active = doc.and_then(|id| self.editors.read(cx).doc(id).map(|d| d.path.clone()));
        let registry = &self.lsp.read(cx).registry;
        active
            .and_then(|p| {
                let (folder, run) = (registry.folder_of(&p), registry.run_root_of(&p));
                let run = run.filter(|run| folder.is_none_or(|f| run.starts_with(f)));
                run.or(folder).map(Path::to_path_buf)
            })
            .or_else(|| {
                self.workspace
                    .projects
                    .iter()
                    .find(|p| p.available)
                    .map(|p| p.root.clone())
            })
    }

    /// Errors and warnings in [`Self::problems_folder`], while its language
    /// servers are on (`067`) or a task reported some (`076`).
    pub(crate) fn lsp_problem_counts(&self, cx: &App) -> Option<(usize, usize)> {
        self.problems_folder(cx)
            .filter(|f| self.lsp_folder_on(f, cx) || self.lsp.read(cx).registry.task_count(f) > 0)
            .map(|f| self.lsp.read(cx).registry.counts(&f))
    }

    /// Whether `root`'s servers are on (its switch), whatever runs now.
    pub(crate) fn lsp_folder_on(&self, root: &Path, cx: &App) -> bool {
        self.lsp
            .read(cx)
            .plan(root)
            .is_some_and(|p| p.state == FolderSwitch::On)
    }

    /// Tabs opened, closed or reloaded: every text buffer's path and text.
    pub(crate) fn lsp_sync_docs(&mut self, cx: &mut Context<Self>) {
        let mut texts: Vec<(PathBuf, String)> = Vec::new();
        for doc in self.editors.read(cx).docs() {
            if doc.picture.as_ref().is_some_and(|p| p.kind.is_raster())
                || texts.iter().any(|(p, _)| *p == doc.path)
            {
                continue;
            }
            texts.push((doc.path.clone(), doc.state.read(cx).value().to_string()));
        }
        let opened = self.lsp.update(cx, |lsp, cx| {
            let opened = lsp.sync(texts);
            // A file opened while its server already runs: its symbols.
            if !opened.is_empty() {
                cx.notify();
            }
            opened
        });
        self.lsp_ask_offers(&opened, cx);
        let model = self.lsp.downgrade();
        let docs: Vec<_> = (self.editors.read(cx).docs().iter())
            .map(|d| (d.id, d.path.clone(), d.state.clone()))
            .collect();
        let shell = cx.entity().downgrade();
        for (id, path, state) in docs {
            let model = model.clone();
            let shell = shell.clone();
            let typed = self.completing.typed.clone();
            if state.read(cx).lsp().hover_provider.is_none() {
                // Its own popover of a problem: the card stands for it.
                cx.observe(&state, |_, state, cx| {
                    state.update(cx, |state, cx| state.clear_diagnostic_popover(cx))
                })
                .detach();
            }
            state.update(cx, |state, _| {
                let lsp = state.lsp_mut();
                if lsp.hover_provider.is_some() {
                    return;
                }
                lsp.hover_provider = Some(Rc::new(HoverDocs {
                    shell: shell.clone(),
                    doc: id,
                }));
                lsp.completion_provider = Some(Rc::new(Typed {
                    lsp: model.clone(),
                    shell: shell.clone(),
                    doc: id,
                    path: path.clone(),
                    typed: typed.clone(),
                }));
                let last = LastAnswer::default();
                lsp.definition_provider = Some(Rc::new(Definitions {
                    lsp: model,
                    path: path.clone(),
                    last: last.clone(),
                }));
                lsp.show_document = Some(Rc::new(move |_, window, cx| {
                    let Some((asked, found)) = last.borrow().clone() else {
                        return false;
                    };
                    let shell = shell.clone();
                    // The component calls this while it updates the
                    // editor's state, which opening the definition reads:
                    // open it once that update is over.
                    window.defer(cx, move |window, cx| {
                        let _ = shell.update(cx, |shell, cx| {
                            shell.lsp_show_locations(asked, found, Show::Go, window, cx)
                        });
                    });
                    true
                }));
            });
        }
    }

    /// The text of `id` changed: its path's new text.
    pub(crate) fn lsp_edited(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some((path, text)) = self
            .editors
            .read(cx)
            .doc(id)
            .map(|d| (d.path.clone(), d.state.read(cx).value().to_string()))
        else {
            return;
        };
        let open = self.lsp.update(cx, |lsp, _| {
            let open = lsp.open.contains(&path);
            if open {
                lsp.registry.sync(&path, &text);
            }
            open
        });
        // The component dropped them on the edit; back, moved with the text.
        if open {
            self.lsp_fetch_symbols(path.clone(), SYMBOLS_DELAY, cx);
            self.lsp_push_diagnostics(&path, cx);
        }
        self.follow_bulb(cx);
    }

    /// The servers reported: the tabs of each path whose diagnostics
    /// changed get them.
    fn lsp_changed(&mut self, _: Entity<LspModel>, cx: &mut Context<Self>) {
        let changed: Vec<PathBuf> = {
            let lsp = self.lsp.read(cx);
            lsp.open
                .iter()
                .filter(|p| lsp.pushed.get(*p) != Some(&lsp.registry.diagnostics_generation(p)))
                .cloned()
                .collect()
        };
        for path in changed {
            self.lsp_push_diagnostics(&path, cx);
        }
        // A server became ready for a file: its symbols.
        let unasked: Vec<PathBuf> = {
            let lsp = self.lsp.read(cx);
            lsp.open
                .iter()
                .filter(|p| !lsp.symbol_tasks.contains_key(*p) && lsp.registry.has_server(p))
                .cloned()
                .collect()
        };
        for path in unasked {
            self.lsp_fetch_symbols(path, Duration::ZERO, cx);
        }
        self.follow_bulb(cx);
        cx.notify();
    }

    /// Asks for `path`'s symbols after `delay`; a newer ask replaces it.
    fn lsp_fetch_symbols(&mut self, path: PathBuf, delay: Duration, cx: &mut Context<Self>) {
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let Ok(Some(request)) = this.update(cx, |this, cx| {
                this.lsp.read(cx).registry.document_symbols(&path)
            }) else {
                return;
            };
            let Ok(found) = request.await else { return };
            this.update(cx, |this, cx| {
                this.lsp
                    .update(cx, |lsp, _| lsp.symbols.insert(path, found));
                cx.notify();
            })
            .ok();
        });
        self.lsp
            .update(cx, |lsp, _| lsp.symbol_tasks.insert(key, task));
    }

    /// The symbols around the cursor of `id`, outermost first, with where
    /// each starts (US6); none when no server serves the file.
    pub(crate) fn symbol_chain(&self, id: DocId, cx: &App) -> Vec<(String, usize)> {
        let Some(doc) = self.editors.read(cx).doc(id) else {
            return Vec::new();
        };
        let lsp = self.lsp.read(cx);
        if !lsp.registry.has_server(&doc.path) {
            return Vec::new();
        }
        let Some(symbols) = lsp.symbols.get(&doc.path) else {
            return Vec::new();
        };
        let offset = doc.state.read(cx).cursor();
        coris_lsp::symbols::symbol_chain(symbols, offset)
            .into_iter()
            .map(|s| (s.name.clone(), s.selection.start))
            .collect()
    }

    /// The active file's symbols for the palette's `@` and SYMBOLS group,
    /// or why there are none (US10 s1, s3, s4).
    pub(crate) fn lsp_palette_symbols(
        &self,
        cx: &App,
    ) -> (Vec<crate::palette::PaletteSymbol>, Option<String>) {
        let Some(doc) = self
            .active_doc()
            .and_then(|id| self.editors.read(cx).doc(id))
        else {
            return (Vec::new(), None);
        };
        let lsp = self.lsp.read(cx);
        if !lsp.registry.has_server(&doc.path) {
            let folder = lsp
                .registry
                .folder_of(&doc.path)
                .map(Path::to_path_buf)
                .or_else(|| self.problems_folder(cx));
            let off = folder.map(|f| {
                format!(
                    "Language servers are off for {}",
                    crate::tasks_panel::folder_name(self, &f)
                )
            });
            return (Vec::new(), off);
        }
        let Some(symbols) = lsp.symbols.get(&doc.path) else {
            return (Vec::new(), None);
        };
        let text = doc.state.read(cx).value();
        let found = coris_lsp::symbols::flatten(symbols)
            .into_iter()
            .map(|s| crate::palette::PaletteSymbol {
                kind: s.kind.clone(),
                name: s.name.clone(),
                path: doc.path.clone(),
                line: text
                    .get(..s.selection.start)
                    .map_or(0, |t| t.matches('\n').count()) as u32
                    + 1,
            })
            .collect();
        (found, None)
    }

    /// A path bar symbol was clicked: the cursor goes to it (US6 s4).
    pub(crate) fn go_to_symbol_at(
        &mut self,
        id: DocId,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.editors.read(cx).doc(id).map(|d| d.state.clone()) else {
            return;
        };
        state.update(cx, |state, cx| {
            let at = state.text().offset_to_position(offset);
            state.set_cursor_position(at, window, cx);
            state.focus(window, cx);
        });
    }

    /// Puts the registry's diagnostics of `path` into its tabs: underlines,
    /// row marks, and the end-of-line message through the inlay hints.
    pub(crate) fn lsp_push_diagnostics(&mut self, path: &Path, cx: &mut Context<Self>) {
        let (items, generation) = {
            let lsp = self.lsp.read(cx);
            (
                lsp.registry.diagnostics(path),
                lsp.registry.diagnostics_generation(path),
            )
        };
        self.lsp.update(cx, |lsp, _| {
            lsp.pushed.insert(path.to_path_buf(), generation);
        });
        let mut rows: BTreeMap<usize, Severity> = BTreeMap::new();
        for item in &items {
            let row = item.line.saturating_sub(1) as usize;
            let worst = rows.entry(row).or_insert(item.severity);
            if item.severity < *worst {
                *worst = item.severity;
            }
        }
        let rows: Vec<(usize, Severity)> = rows.into_iter().collect();
        let model = self.lsp.downgrade();
        for id in self.editors.read(cx).docs_of(path) {
            let Some(state) = self.editors.read(cx).doc(id).map(|d| d.state.clone()) else {
                continue;
            };
            state.update(cx, |state, cx| {
                let text = state.value().to_string();
                if let Some(set) = state.diagnostics_mut() {
                    set.clear();
                    set.extend(items.iter().map(|d| component_diagnostic(d, &text)));
                }
                let lsp = state.lsp_mut();
                if lsp.inlay_hint_provider.is_none() {
                    lsp.inlay_hint_provider = Some(Rc::new(ProblemHints {
                        lsp: model.clone(),
                        path: path.to_path_buf(),
                    }));
                }
                state.refresh(cx);
            });
            self.editors.update(cx, |editors, cx| {
                editors.set_problem_rows(id, rows.clone(), cx)
            });
        }
    }

    pub(crate) fn lsp_saved(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(path) = self.editors.read(cx).doc(id).map(|d| d.path.clone()) else {
            return;
        };
        self.lsp_edited(id, cx);
        self.lsp.update(cx, |lsp, _| lsp.registry.save(&path));
    }

    /// Files in `dir` changed on disk; the servers hear of those not open.
    pub(crate) fn lsp_dir_changed(&mut self, dir: &Path, cx: &mut Context<Self>) {
        let lsp = self.lsp.read(cx);
        if lsp.registry.running() == 0 || lsp.registry.folder_of(dir).is_none() {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .take(500)
            .collect();
        self.lsp
            .update(cx, |lsp, _| lsp.registry.files_changed(&files));
    }
}

#[cfg(any(test, feature = "visual-test"))]
impl Shell {
    /// Trusts `root` and turns its servers on, before a launcher is set.
    pub(crate) fn trust_with_lsp(&mut self, root: &Path, cx: &mut Context<Self>) {
        self.state.set_trusted(root, true).expect("trusted");
        self.lsp
            .update(cx, |lsp, _| lsp.on.insert(root.to_path_buf()));
    }

    /// Servers from `launcher` (the fake), started at once.
    pub(crate) fn set_lsp_launcher(&mut self, launcher: Launcher, cx: &mut Context<Self>) {
        let on = self.lsp.read(cx).on.clone();
        self.lsp = LspModel::new(launcher, true, cx);
        self.lsp.update(cx, |lsp, _| lsp.on = on);
        cx.observe(&self.lsp, Self::lsp_changed).detach();
        self.refresh_lsp(cx);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use coris_lsp::testing::Script;
    use coris_project::FsEvent;
    use gpui_kit::{TestAppContext, Window};
    use serde_json::{Value, json};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::with;

    /// User settings with only the declared `fake` server, for `.txt` files.
    pub(crate) fn fake_only() -> Value {
        json!({ "lsp": { "servers": {
            "rust-analyzer": { "enabled": false },
            "taplo": { "enabled": false },
            "fake": { "command": "fake", "extensions": ["txt"] }
        } } })
    }

    /// The user's settings file of `o`.
    pub(crate) fn user_text(o: &Opened) -> String {
        let file = o
            .proj()
            .parent()
            .unwrap()
            .join("user")
            .join("settings.json");
        std::fs::read_to_string(file).unwrap_or_default()
    }

    /// Whether the test folder's servers are on.
    pub(crate) fn is_on(cx: &mut TestAppContext, o: &Opened) -> bool {
        cx.update(|cx| o.shell.read(cx).lsp_folder_on(&o.proj(), cx))
    }

    /// `proj` with `a.txt` and the user settings `user`: trusted with its
    /// servers on, or not trusted; servers are the fake running `script`.
    pub(crate) fn open_lsp(
        cx: &mut TestAppContext,
        user: Value,
        trusted: bool,
        script: &Script,
    ) -> Opened {
        let o = open_proj(cx, |proj| {
            write(proj, "a.txt", "hello\n");
            write(proj, "b.txt", "other\n");
            write(
                &proj.parent().unwrap().join("user"),
                "settings.json",
                &user.to_string(),
            );
        });
        let given = script.clone();
        let root = o.proj();
        act(cx, &o, move |shell, _, cx| {
            if trusted {
                shell.trust_with_lsp(&root, cx);
            }
            shell.set_lsp_launcher(Launcher::Fake(Arc::new(move |_| given.clone())), cx);
        });
        o
    }

    /// [`open_lsp`], trusted and with its servers off.
    pub(crate) fn open_off(cx: &mut TestAppContext, user: Value, script: &Script) -> Opened {
        let o = open_lsp(cx, user, false, script);
        let root = o.proj();
        act(cx, &o, |s, w, cx| s.set_folder_trust(root, true, w, cx));
        o
    }

    /// Turns the test folder's servers on, as every switch does.
    pub(crate) fn turn_on(cx: &mut TestAppContext, o: &Opened) {
        let root = o.proj();
        act(cx, o, |s, w, cx| s.set_lsp_enabled(root, true, w, cx));
    }

    pub(crate) fn act<R>(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> R {
        let shell = o.shell.clone();
        let out = cx
            .update_window(o.window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| f(shell, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
        out
    }

    /// Runs the window until `done` holds, for up to 3 s: the servers are
    /// threads outside the test's executor.
    pub(crate) fn wait(
        cx: &mut TestAppContext,
        what: &str,
        mut done: impl FnMut(&mut TestAppContext) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            // Past the 50 ms the pump waits after a redraw.
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub(crate) fn received(
        cx: &mut TestAppContext,
        script: &Script,
        method: &str,
        count: usize,
    ) -> Vec<Value> {
        let recorder = script.recorder.clone();
        wait(cx, method, |_| recorder.with(method).len() >= count);
        recorder.with(method)
    }

    pub(crate) fn open(cx: &mut TestAppContext, o: &Opened, rel: &str) -> DocId {
        let path = o.proj().join(rel);
        act(cx, o, |s, w, cx| {
            s.open_file(path.clone(), w, cx);
            s.editors.read(cx).find(&path).unwrap()
        })
    }

    #[gpui_kit::test]
    fn buffers_reach_the_server_as_typed_saved_reloaded_and_closed(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), true, &script);
        let id = open(cx, &o, "a.txt");
        let opened = received(cx, &script, "textDocument/didOpen", 1);
        assert_eq!(opened[0]["params"]["textDocument"]["text"], "hello\n");

        // Typing sends the changed span only.
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert("Hi ", window, cx))
        })
        .unwrap();
        let changes = received(cx, &script, "textDocument/didChange", 1);
        let change = &changes[0]["params"]["contentChanges"][0];
        assert_eq!(change["text"], "Hi ");
        assert_eq!(
            change["range"]["start"],
            json!({ "line": 0, "character": 0 })
        );

        act(cx, &o, |s, _, cx| s.save_active(cx));
        received(cx, &script, "textDocument/didSave", 1);

        // Changed on disk and reloaded: the new text is sent.
        write(&o.proj(), "a.txt", "reloaded\n");
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(o.proj()));
        let changes = received(cx, &script, "textDocument/didChange", 2);
        assert!(
            changes[1]["params"]["contentChanges"][0]["text"]
                .as_str()
                .unwrap()
                .contains("reloaded")
        );

        act(cx, &o, |s, _, cx| s.close_doc(id, cx));
        received(cx, &script, "textDocument/didClose", 1);
    }

    fn diagnostic(line: u32, start: u32, end: u32, severity: u8, message: &str) -> Value {
        json!({
            "range": { "start": { "line": line, "character": start },
                       "end": { "line": line, "character": end } },
            "severity": severity, "message": message, "source": "fake"
        })
    }

    fn underlines(cx: &mut TestAppContext, o: &Opened, id: DocId) -> Vec<std::ops::Range<usize>> {
        cx.update(|cx| {
            let state = o
                .shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone();
            let state = state.read(cx);
            state
                .diagnostics()
                .map(|set| set.range(0..usize::MAX).map(|e| e.range.clone()).collect())
                .unwrap_or_default()
        })
    }

    #[gpui_kit::test]
    fn problems_show_in_the_text_follow_edits_and_take_f8(cx: &mut TestAppContext) {
        // Answers on open and save only, so edits are moved by Coris.
        let script = Script {
            hang: vec!["textDocument/didChange".into()],
            ..Default::default()
        }
        .publish(
            "c.txt",
            json!([
                diagnostic(0, 0, 5, 1, "bad hello"),
                diagnostic(1, 0, 5, 2, "meh")
            ]),
        );
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "c.txt", "hello\nworld\n");
        let id = open(cx, &o, "c.txt");
        wait(cx, "underlines", |cx| underlines(cx, &o, id).len() == 2);
        assert_eq!(underlines(cx, &o, id), [0..5, 6..11]);
        let rows = cx.update(|cx| o.shell.read(cx).editors.read(cx).problem_rows(id));
        assert_eq!(rows, [(0, Severity::Error), (1, Severity::Warning)]);
        assert_eq!(
            crate::git_panel::tests::label(cx, o.window, "status-problems"),
            "1 error, 1 warning"
        );

        // Typing before them moves them with the text.
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        cx.update_window(o.window.into(), |_, window, cx| {
            state.update(cx, |s, cx| s.insert("Hi ", window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(underlines(cx, &o, id), [3..8, 9..14]);

        // F8 from the cursor (after "Hi ") goes to the next one, then wraps.
        let cursor = |cx: &mut TestAppContext| cx.update(|cx| state.read(cx).cursor_position());
        act(cx, &o, |s, w, cx| s.go_to_problem(true, w, cx));
        assert_eq!(cursor(cx), Position::new(1, 0));
        act(cx, &o, |s, w, cx| s.go_to_problem(true, w, cx));
        assert_eq!(cursor(cx), Position::new(0, 3));
        act(cx, &o, |s, w, cx| s.go_to_problem(false, w, cx));
        assert_eq!(cursor(cx), Position::new(1, 0));

        // A new publish (on save) replaces them.
        act(cx, &o, |s, _, cx| s.save_active(cx));
        wait(cx, "republished", |cx| {
            underlines(cx, &o, id) == [0..5, 9..14]
        });
    }

    /// What the hover card for `id` at the cursor says besides problems, once
    /// settled.
    fn hover_at(cx: &mut TestAppContext, o: &Opened, id: DocId, at: Position) -> Option<String> {
        cx.update_window(o.window.into(), |_, window, cx| {
            let doc = o.shell.read(cx).editors.read(cx).doc(id).unwrap();
            doc.state.clone().update(cx, |s, cx| {
                s.set_cursor_position(at, window, cx);
                s.show_hover(window, cx);
            })
        })
        .unwrap();
        // The answer comes from the server's thread.
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            cx.run_until_parked();
        }
        present(cx, o.window, "hover-docs").then(|| label(cx, o.window, "hover-docs"))
    }

    #[gpui_kit::test]
    fn hover_shows_problems_first_then_the_answer_and_nothing_when_empty(cx: &mut TestAppContext) {
        let script = Script::default()
            .reply(
                "textDocument/hover",
                json!({ "contents": [{ "language": "", "value": "fn hello()" }, "Says hi."] }),
            )
            .publish("c.txt", json!([diagnostic(0, 0, 5, 1, "bad hello")]));
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "c.txt", "hello\nworld\n");
        let id = open(cx, &o, "c.txt");
        wait(cx, "underlines", |cx| underlines(cx, &o, id).len() == 1);

        // At the problem, its message first.
        let answer = "```txt\nfn hello()\n```\n\n---\n\nSays hi.";
        assert_eq!(hover_at(cx, &o, id, Position::new(0, 2)).unwrap(), answer);
        assert_eq!(
            label(cx, o.window, "problem-card-0"),
            "bad hello \u{b7} fake"
        );
        // Away from the problem, the answer alone.
        assert_eq!(hover_at(cx, &o, id, Position::new(1, 2)).unwrap(), answer);
        assert!(!present(cx, o.window, "problem-card-0"));
    }

    /// `075`: what opens over the text is as large as the text.
    #[gpui_kit::test]
    fn the_hover_follows_editor_font_size_and_the_mouse(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let script =
            Script::default().reply("textDocument/hover", json!({ "contents": "Says hi." }));
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "c.txt", &"hello world\n".repeat(30));
        let id = open(cx, &o, "c.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        let size = |cx: &mut TestAppContext| {
            assert!(hover_at(cx, &o, id, Position::new(20, 2)).is_some());
            let docs = with(cx, o.window, |w, _| w.find("hover-docs").bounds());
            let word = act(cx, &o, |s, _, cx| {
                let state = &s.editors.read(cx).doc(id).unwrap().state;
                crate::code_actions::place_of(state, 20 * 12 + 2, cx).unwrap()
            });
            assert!(docs.bottom() <= word.top(), "above the line");
            (docs.size, word.center())
        };
        let (small, _) = size(cx);
        act(cx, &o, |s, _, cx| {
            let scope = coris_settings::Scope::User;
            s.settings
                .write(scope, "editor.font_size", 20.into())
                .unwrap();
            s.apply_settings_change(cx);
            s.drop_notes(cx);
        });
        let (large, word) = size(cx);
        assert!(large.height > small.height && large.width > small.width);

        // Off the word it goes.
        let away = gpui_kit::point(word.x + gpui_kit::px(300.), word.y);
        let mut mouse = gpui_kit::VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(away, None, gpui_kit::Modifiers::default());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "hover-card"));
    }

    #[gpui_kit::test]
    fn no_answer_and_no_problem_shows_no_popover(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), true, &script);
        let id = open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        assert_eq!(hover_at(cx, &o, id, Position::new(0, 1)), None);
        assert!(!present(cx, o.window, "hover-card"));
        assert_eq!(received(cx, &script, "textDocument/hover", 1).len(), 1);
    }

    /// The servers of `o` run `script` from now on (before any starts),
    /// for scripts that name the folder's paths.
    pub(crate) fn relaunch(cx: &mut TestAppContext, o: &Opened, script: &Script) {
        let given = script.clone();
        act(cx, o, move |shell, _, cx| {
            shell.set_lsp_launcher(Launcher::Fake(Arc::new(move |_| given.clone())), cx)
        });
    }

    pub(crate) fn place(path: &Path, line: u32, start: u32, end: u32) -> Value {
        json!({ "uri": format!("file://{}", path.display()),
                "range": { "start": { "line": line, "character": start },
                           "end": { "line": line, "character": end } } })
    }

    /// The active file's name and cursor.
    pub(crate) fn here(cx: &mut TestAppContext, o: &Opened) -> (String, Position) {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap();
            let name = doc.path.file_name().unwrap().to_string_lossy().into_owned();
            (name, doc.state.read(cx).cursor_position())
        })
    }

    /// Opens `rel` with the cursor at `at` and waits for its server.
    pub(crate) fn open_at(
        cx: &mut TestAppContext,
        o: &Opened,
        script: &Script,
        rel: &str,
        at: Position,
    ) {
        let id = open(cx, o, rel);
        received(cx, script, "textDocument/didOpen", 1);
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        with(cx, o.window, |window, cx| {
            state.update(cx, |s, cx| s.set_cursor_position(at, window, cx))
        });
    }

    fn go(cx: &mut TestAppContext, o: &Opened, references: bool) {
        let (kind, show) = match references {
            true => (AskedKind::References, Show::List),
            false => (AskedKind::Definitions, Show::Go),
        };
        ask(cx, o, kind, show);
    }

    fn ask(cx: &mut TestAppContext, o: &Opened, kind: AskedKind, show: Show) {
        act(cx, o, |s, w, cx| s.lsp_go_to(kind, show, w, cx));
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            cx.run_until_parked();
        }
    }

    #[gpui_kit::test]
    fn f12_opens_the_definition_and_go_back_returns(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let b = o.proj().join("b.txt");
        let script =
            Script::default().reply("textDocument/definition", json!([place(&b, 0, 1, 4)]));
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        go(cx, &o, false);
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(0, 1)));
        act(cx, &o, |s, w, cx| s.go_back(w, cx));
        assert_eq!(here(cx, &o).0, "a.txt");
    }

    #[gpui_kit::test]
    fn cmd_click_goes_through_the_component_to_the_definition(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let b = o.proj().join("b.txt");
        let script =
            Script::default().reply("textDocument/definition", json!([place(&b, 0, 1, 4)]));
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        let state = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap()
                .state
                .clone()
        });
        // What the component does on a Cmd/Ctrl hover, then the click.
        let task = cx
            .update_window(o.window.into(), |_, window, cx| {
                let (provider, text) = state.update(cx, |s, _| {
                    (
                        s.lsp_mut().definition_provider.clone().unwrap(),
                        s.text().clone(),
                    )
                });
                provider.definitions(&text, 2, window, cx)
            })
            .unwrap();
        let mut task = task;
        let links = loop {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
            if let Some(result) = futures::FutureExt::now_or_never(&mut task) {
                break result.unwrap();
            }
        };
        assert_eq!(links.len(), 1);
        let underline = links[0].origin_selection_range.unwrap();
        assert_eq!((underline.start.character, underline.end.character), (0, 5));
        let params = lsp_types::ShowDocumentParams {
            uri: links[0].target_uri.clone(),
            external: Some(false),
            take_focus: Some(true),
            selection: Some(links[0].target_selection_range),
        };
        // The component calls it while it updates the editor's state.
        let shown = cx
            .update_window(o.window.into(), |_, window, cx| {
                state.update(cx, |s, cx| {
                    let handler = s.lsp_mut().show_document.clone().unwrap();
                    handler(&params, window, cx)
                })
            })
            .unwrap();
        assert!(shown);
        cx.run_until_parked();
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(0, 1)));
    }

    use crate::RightTab;
    use crate::git_panel::tests::{click, label, present};

    /// a.txt: "hello"; c.txt: "say hello", "hello". Two definitions and
    /// three references of hello, the cursor on it in a.txt.
    fn open_hello(cx: &mut TestAppContext) -> (Opened, Script) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        write(&o.proj(), "c.txt", "say hello\nhello\n");
        let (a, c) = (o.proj().join("a.txt"), o.proj().join("c.txt"));
        let script = Script::default()
            .reply(
                "textDocument/definition",
                json!([place(&a, 0, 0, 5), place(&c, 1, 0, 5)]),
            )
            .reply(
                "textDocument/references",
                json!([place(&a, 0, 0, 5), place(&c, 0, 4, 9), place(&c, 1, 0, 5)]),
            );
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        (o, script)
    }

    fn right(cx: &mut TestAppContext, o: &Opened) -> RightTab {
        cx.update(|cx| o.shell.read(cx).right)
    }

    /// Whether the keys go to the list of the References tab.
    pub(crate) fn list_focused(cx: &mut TestAppContext, o: &Opened) -> bool {
        with(cx, o.window, |w, cx| {
            let focus = o.shell.read(cx).references.read(cx).focus.clone();
            focus.is_focused(w)
        })
    }

    pub(crate) fn keys(cx: &mut TestAppContext, o: &Opened, keys: &str) {
        cx.simulate_keystrokes(o.window.into(), keys);
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    /// US5 s3, s4, s8, s9: the lists have a tab of their own, and Search
    /// keeps its list.
    #[gpui_kit::test]
    fn several_definitions_and_references_list_in_the_references_tab(cx: &mut TestAppContext) {
        let (o, _) = open_hello(cx);
        assert!(!present(cx, o.window, "right-tab-References"));
        act(cx, &o, |s, w, cx| {
            s.search
                .update(cx, |search, cx| search.set_query("say", w, cx))
        });
        wait(cx, "the search", |cx| {
            cx.update(|cx| !o.shell.read(cx).search.read(cx).is_empty())
        });
        go(cx, &o, false);
        assert_eq!(here(cx, &o).0, "a.txt", "several: nothing moves");
        assert_eq!(right(cx, &o), RightTab::References);
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "2 results in 2 files for hello"
        );
        assert_eq!(
            label(cx, o.window, "references-tree"),
            "Definitions of hello"
        );
        go(cx, &o, true);
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "3 results in 2 files for hello"
        );
        assert!(list_focused(cx, &o));

        // A click shows the place in a preview tab; the list keeps the keys.
        click(cx, o.window, "reference-proj/c.txt-0");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(0, 4)));
        assert_eq!(label(cx, o.window, "match-counter"), "Reference 2 of 3");
        assert!(list_focused(cx, &o));
        let preview = cx.update(|cx| o.shell.read(cx).file_tabs(cx)[1].preview);
        assert!(preview);
        // F4 and Shift F4 go through the references, the list used last.
        keys(cx, &o, "f4");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(1, 0)));
        assert!(!list_focused(cx, &o));
        keys(cx, &o, "f4");
        assert_eq!(here(cx, &o), ("a.txt".into(), Position::new(0, 0)));
        keys(cx, &o, "shift-f4");
        assert_eq!(label(cx, o.window, "match-counter"), "Reference 3 of 3");

        // The search has its own list, which F4 follows once it is used.
        click(cx, o.window, "right-tab-Search");
        assert!(present(cx, o.window, "search-match-proj-c.txt-0"));
        click(cx, o.window, "search-match-proj-c.txt-0");
        assert_eq!(label(cx, o.window, "match-counter"), "Match 1 of 1");
        keys(cx, &o, "f4");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(0, 0)));
    }

    /// `084` US3: one place opens unless the list was asked for, several are
    /// listed, and the list is asked again and stepped through.
    #[gpui_kit::test]
    fn type_definitions_and_implementations_open_or_list(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        write(&o.proj(), "c.txt", "say hello\nhello\n");
        let (b, c) = (o.proj().join("b.txt"), o.proj().join("c.txt"));
        let script = Script::default()
            .reply("textDocument/typeDefinition", json!([place(&b, 0, 1, 4)]))
            .reply(
                "textDocument/implementation",
                json!([place(&c, 0, 4, 9), place(&c, 1, 0, 5)]),
            );
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        ask(cx, &o, AskedKind::TypeDefinitions, Show::Go);
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(0, 1)));
        act(cx, &o, |s, w, cx| s.go_back(w, cx));
        assert_eq!(here(cx, &o).0, "a.txt");

        ask(cx, &o, AskedKind::Implementations, Show::Go);
        assert_eq!(here(cx, &o).0, "a.txt", "several: nothing moves");
        assert_eq!(
            label(cx, o.window, "references-tree"),
            "Implementations of hello"
        );
        keys(cx, &o, "f4");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(0, 4)));
        assert_eq!(
            label(cx, o.window, "match-counter"),
            "Implementation 1 of 2"
        );
        let asked = cx.update(|cx| {
            let shell = o.shell.read(cx);
            asked_at(
                AskedKind::Implementations,
                &shell.workspace.projects[0].root.join("a.txt"),
                "hello\n",
                2,
            )
        });
        act(cx, &o, |s, w, cx| s.lsp_ask(asked, 2, Show::Again, w, cx));
        received(cx, &script, "textDocument/implementation", 2);
        wait(cx, "the list again", |cx| list_focused(cx, &o));
    }

    #[gpui_kit::test]
    fn find_all_lists_a_single_implementation(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let b = o.proj().join("b.txt");
        let script =
            Script::default().reply("textDocument/implementation", json!([place(&b, 0, 1, 4)]));
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        ask(cx, &o, AskedKind::Implementations, Show::List);
        assert_eq!(here(cx, &o).0, "a.txt");
        assert_eq!(right(cx, &o), RightTab::References);
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "1 result in 1 file for hello"
        );
        ask(cx, &o, AskedKind::Implementations, Show::Go);
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(0, 1)));
    }

    /// `084` US3.6, US3.7, FR-017.
    #[gpui_kit::test]
    fn nothing_offered_nothing_found_and_no_server_say_so(cx: &mut TestAppContext) {
        let toast = |cx: &mut TestAppContext, o: &Opened| {
            with(cx, o.window, |w, cx| crate::toast::texts(w, cx))
        };
        let part = Script {
            capabilities: Some(json!({ "textDocumentSync": 2, "implementationProvider": true })),
            ..Script::default()
        };
        let o = open_lsp(cx, fake_only(), true, &part);
        open_at(cx, &o, &part, "a.txt", Position::new(0, 2));
        ask(cx, &o, AskedKind::TypeDefinitions, Show::Go);
        let not_offered = "The language server does not offer this";
        assert_eq!(toast(cx, &o), [not_offered]);
        ask(cx, &o, AskedKind::Implementations, Show::Go);
        assert!(toast(cx, &o).contains(&"No implementations found for hello".to_owned()));

        let off = Script::default();
        let o = open_lsp(cx, json!({}), true, &off);
        open(cx, &o, "a.txt");
        ask(cx, &o, AskedKind::Implementations, Show::List);
        assert!(off.recorder.with("initialize").is_empty(), "nothing starts");
    }

    /// US5 s10: rows are dismissed with the button and with Delete.
    #[gpui_kit::test]
    fn references_are_dismissed_with_the_button_and_delete(cx: &mut TestAppContext) {
        let (o, _) = open_hello(cx);
        go(cx, &o, true);
        click(cx, o.window, "reference-proj/c.txt-0");
        click(cx, o.window, "reference-proj/c.txt-0-dismiss");
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "2 results in 2 files for hello"
        );
        // The next row is selected: Enter goes to it.
        keys(cx, &o, "enter");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(1, 0)));
        assert!(!list_focused(cx, &o), "Enter goes to the editor");
        click(cx, o.window, "right-tab-References");
        keys(cx, &o, "backspace");
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "1 result in 1 file for hello"
        );
        // The file's own row, folded and dismissed.
        keys(cx, &o, "left left");
        assert!(!present(cx, o.window, "reference-proj/a.txt-0"));
        keys(cx, &o, "right down");
        assert!(present(cx, o.window, "reference-proj/a.txt-0"));
        keys(cx, &o, "up delete");
        assert!(present(cx, o.window, "references-history"));
    }

    /// US5 s11: Clear leaves the earlier searches, which ask again where
    /// the word is now, also when its file was closed.
    #[gpui_kit::test]
    fn an_earlier_search_runs_again(cx: &mut TestAppContext) {
        let (o, script) = open_hello(cx);
        go(cx, &o, true);
        click(cx, o.window, "references-collapse");
        assert!(!present(cx, o.window, "reference-proj/a.txt-0"));
        click(cx, o.window, "references-clear");
        assert!(present(cx, o.window, "references-history"));
        assert!(!present(cx, o.window, "references-summary"));
        // The buttons do nothing now.
        click(cx, o.window, "references-refresh");
        assert_eq!(script.recorder.with("textDocument/references").len(), 1);

        let path = o.proj().join("a.txt");
        act(cx, &o, |s, _, cx| {
            let id = s.editors.read(cx).find(&path).unwrap();
            s.editors.update(cx, |e, cx| e.close(id, cx));
        });
        write(&o.proj(), "a.txt", "new\nhello\n");
        click(cx, o.window, "references-again-0");
        let asked = received(cx, &script, "textDocument/references", 2);
        assert_eq!(asked[1]["params"]["position"]["line"], 1);
        wait(cx, "the list", |cx| {
            cx.update(|cx| !o.shell.read(cx).references.read(cx).is_empty())
        });
        assert_eq!(here(cx, &o).0, "a.txt");
        assert!(list_focused(cx, &o));
        click(cx, o.window, "references-refresh");
        received(cx, &script, "textDocument/references", 3);

        // Another workspace has no list, and no icon.
        let proj = o.proj();
        act(cx, &o, |s, w, cx| {
            s.open_workspace(coris_workspace::Workspace::single(proj), w, cx)
        });
        assert!(!present(cx, o.window, "right-tab-References"));
        assert_ne!(right(cx, &o), RightTab::References);
    }

    #[gpui_kit::test]
    fn no_answer_says_so_and_nothing_moves(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), true, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        go(cx, &o, false);
        go(cx, &o, true);
        assert_eq!(here(cx, &o), ("a.txt".into(), Position::new(0, 2)));
        let texts = with(cx, o.window, |window, cx| crate::toast::texts(window, cx));
        assert!(
            texts.iter().any(|t| t == "No definition found for hello"),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|t| t == "No references found for hello"),
            "{texts:?}"
        );
    }

    #[gpui_kit::test]
    fn a_definition_outside_the_folders_opens_read_only(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let lib = o.dir.path().join("lib").join("std.txt");
        write(lib.parent().unwrap(), "std.txt", "pub fn hello\n");
        let script =
            Script::default().reply("textDocument/definition", json!([place(&lib, 0, 7, 12)]));
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 2));
        go(cx, &o, false);
        assert_eq!(here(cx, &o), ("std.txt".into(), Position::new(0, 7)));
        assert!(crate::git_panel::tests::present(
            cx,
            o.window,
            "path-read-only"
        ));
        // The server that answered is given the file.
        received(cx, &script, "textDocument/didOpen", 2);
        // Typing does nothing.
        let editable = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap();
            doc.state.read(cx).is_editable()
        });
        assert!(!editable);
        cx.simulate_input(o.window.into(), "x");
        let text = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap();
            doc.state.read(cx).value().to_string()
        });
        assert_eq!(text, "pub fn hello\n");
    }

    #[gpui_kit::test]
    fn the_path_bar_ends_with_the_symbols_around_the_cursor(cx: &mut TestAppContext) {
        let range = |l0: u32, c0: u32, l1: u32, c1: u32| {
            json!({ "start": { "line": l0, "character": c0 },
                    "end": { "line": l1, "character": c1 } })
        };
        let script = Script::default().reply(
            "textDocument/documentSymbol",
            json!([{ "name": "Order", "kind": 23, "range": range(0, 0, 2, 1),
                     "selectionRange": range(0, 7, 0, 12),
                     "children": [{ "name": "total", "kind": 6, "range": range(1, 2, 1, 14),
                                    "selectionRange": range(1, 5, 1, 10) }] }]),
        );
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "c.txt", "struct Order {\n  fn total() {}\n}\n");
        open_at(cx, &o, &script, "c.txt", Position::new(1, 8));
        let label =
            |cx: &mut TestAppContext, id: &str| crate::git_panel::tests::label(cx, o.window, id);
        let present =
            |cx: &mut TestAppContext, id: &str| crate::git_panel::tests::present(cx, o.window, id);
        wait(cx, "symbols", |cx| present(cx, "path-symbol-1"));
        assert_eq!(label(cx, "path-symbol-0"), "Order");
        assert_eq!(label(cx, "path-symbol-1"), "total");

        // Clicking the outer one moves the cursor to it.
        crate::git_panel::tests::click(cx, o.window, "path-symbol-0");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(0, 7)));
        assert!(present(cx, "path-symbol-0") && !present(cx, "path-symbol-1"));

        // Outside every symbol: the file name ends it.
        let id = cx.update(|cx| o.shell.read(cx).active_doc().unwrap());
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        with(cx, o.window, |window, cx| {
            state.update(cx, |s, cx| {
                s.set_cursor_position(Position::new(3, 0), window, cx)
            })
        });
        cx.run_until_parked();
        assert!(!present(cx, "path-symbol-0"));
    }

    /// SC-003, SC-004: in a 1 MiB file with a running server, Coris's own
    /// work per keystroke stays under 5 ms, and handing a thousand
    /// diagnostics to the editor fits in the 100 ms after their arrival
    /// with the 50 ms batching.
    #[gpui_kit::test]
    fn a_keystroke_and_a_diagnostics_batch_in_a_1_mib_file_stay_fast(cx: &mut TestAppContext) {
        let line = "let total = order.amount * rate; // some words to fill it\n";
        let text = line.repeat((1 << 20) / line.len());
        let problems: Vec<Value> = (0..1000)
            .map(|i| {
                json!({ "range": { "start": { "line": i * 10, "character": 4 },
                                   "end": { "line": i * 10, "character": 9 } },
                        "severity": 2, "message": "unused" })
            })
            .collect();
        let mut script = Script::default();
        script
            .diagnostics
            .insert("big.txt".into(), Value::Array(problems));
        let o = open_lsp(cx, fake_only(), true, &script);
        write(&o.proj(), "big.txt", &text);
        let id = open(cx, &o, "big.txt");
        let path = o.proj().join("big.txt");
        let shell = o.shell.clone();
        let has = path.clone();
        wait(cx, "diagnostics", move |cx| {
            cx.update(|cx| shell.read(cx).lsp.read(cx).registry.diagnostics(&has).len() == 1000)
        });
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });

        let rounds = 20;
        let mut spent = Duration::ZERO;
        for _ in 0..rounds {
            cx.update_window(o.window.into(), |_, window, cx| {
                state.update(cx, |s, cx| s.insert("x", window, cx))
            })
            .unwrap();
            spent += act(cx, &o, |s, _, cx| {
                let started = Instant::now();
                s.lsp_edited(id, cx);
                started.elapsed()
            });
        }
        let per_key = spent / rounds;
        let push = act(cx, &o, |s, _, cx| {
            let started = Instant::now();
            s.lsp_push_diagnostics(&path, cx);
            started.elapsed()
        });
        // The budgets are for a release build; an unoptimized test build on
        // a shared CI runner has measured up to twice them.
        let slack = if cfg!(debug_assertions) { 4 } else { 1 };
        assert!(per_key < Duration::from_millis(5) * slack, "{per_key:?}");
        assert!(push < Duration::from_millis(50) * slack, "{push:?}");
        assert_eq!(underlines(cx, &o, id).len(), 1000);
    }

    /// SC-007: a server that never answers, not even `initialize`, does
    /// not hold back typing or saving.
    #[gpui_kit::test]
    fn a_hung_server_never_blocks_typing_or_saving(cx: &mut TestAppContext) {
        let script = Script {
            hang: [
                "initialize",
                "shutdown",
                "textDocument/hover",
                "textDocument/documentSymbol",
                "textDocument/completion",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        let o = open_lsp(cx, fake_only(), true, &script);
        let id = open(cx, &o, "a.txt");
        received(cx, &script, "initialize", 1);
        let state = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .doc(id)
                .unwrap()
                .state
                .clone()
        });
        let started = Instant::now();
        for _ in 0..20 {
            cx.update_window(o.window.into(), |_, window, cx| {
                state.update(cx, |s, cx| s.insert("x", window, cx))
            })
            .unwrap();
            cx.run_until_parked();
        }
        act(cx, &o, |s, _, cx| s.save_active(cx));
        cx.run_until_parked();
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        let saved = std::fs::read_to_string(o.proj().join("a.txt")).unwrap();
        assert!(saved.starts_with(&"x".repeat(20)), "{saved}");
    }

    /// The switch lasts while the folder is open and is saved nowhere: a
    /// folder closed and opened again starts off, still trusted.
    #[gpui_kit::test]
    fn a_folder_opened_again_starts_off(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), true, &script);
        let before = user_text(&o);
        received(cx, &script, "initialize", 1);
        let root = o.proj();

        // The same folder as another workspace.
        let again = coris_workspace::Workspace::single(root.clone());
        act(cx, &o, |s, w, cx| s.open_workspace(again, w, cx));
        assert!(!is_on(cx, &o));
        received(cx, &script, "exit", 1);
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&root).unwrap()));

        // Turned on, it lasts through a settings change and no question.
        turn_on(cx, &o);
        received(cx, &script, "initialize", 2);
        act(cx, &o, |s, _, cx| s.apply_settings_change(cx));
        assert!(is_on(cx, &o));

        // Taken out of the workspace and put back.
        act(cx, &o, |s, _, cx| {
            let folders = std::mem::take(&mut s.workspace.projects);
            s.refresh_lsp(cx);
            s.workspace.projects = folders;
            s.refresh_lsp(cx);
        });
        assert!(!is_on(cx, &o));
        assert_eq!(user_text(&o), before, "nothing is saved");
    }

    /// A switch saved by an earlier version turns nothing on.
    #[gpui_kit::test]
    fn a_switch_in_the_settings_file_turns_nothing_on(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), false, &script);
        let root = o.proj();
        let mut old = fake_only();
        old["lsp"]["folders"][coris_settings::folder_key(&root)] = json!({ "enabled": true });
        let file = cx.update(|cx| o.shell.read(cx).settings.user_file().to_path_buf());
        let dir = file.parent().unwrap().to_path_buf();
        write(&dir, "settings.json", &old.to_string());
        act(cx, &o, move |s, w, cx| {
            s.set_folder_trust(root, true, w, cx);
            s.reload_settings_in(&FsEvent::DirChanged(dir), cx);
        });
        open(cx, &o, "a.txt");
        assert!(!is_on(cx, &o));
        assert!(script.recorder.messages().is_empty());
    }

    #[gpui_kit::test]
    fn an_untrusted_folder_sends_nothing(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), false, &script);
        open(cx, &o, "a.txt");
        std::thread::sleep(Duration::from_millis(50));
        cx.run_until_parked();
        assert!(script.recorder.messages().is_empty());
    }
}
