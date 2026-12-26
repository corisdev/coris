//! The status bar's language server item and the panel it opens at the top
//! centre (`019` US1, `083`): per folder its switch and servers, per server
//! its state, logs, restart and stop. A field finds a folder by name, and
//! folders fold.
//!
//! The focus stays in the field. The keys move a highlight over the rows and
//! their buttons ([`Spot`]), so typing filters from anywhere (`083` R2).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use coris_lsp::defs::{Package, ServerDef};
use coris_lsp::plan::FolderSwitch;
use coris_lsp::{ServerKey, ServerState, Urgency};
use coris_project::search::{Matcher, Query};
use coris_settings::Scope;
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{self, Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _, Role,
    ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, TestSupportExt as _, Window, div,
};

use crate::icons::{Codicon, codicon};
use crate::lsp_offer::{InstallRow, RowAction};
use crate::search::highlighted;
use crate::theme::{self, color, size};
use crate::widgets::{dot, key_cap, spinning};
use crate::{Shell, scrollbars};

const LIST_MAX_HEIGHT: f32 = 560.;
const FOLDER_ROW_HEIGHT: f32 = 28.;
const ROW_HEIGHT: f32 = 26.;
const BUTTON_HEIGHT: f32 = 20.;
const LIGHTNING: f32 = 14.;
const STATUS_DOT: f32 = 7.;
const CHEVRON_SLOT: f32 = 16.;
const SERVER_INDENT: f32 = 32.;
/// How often "Running · 4 min" is drawn again.
const TICK: Duration = Duration::from_secs(60);

/// The setting of the workspace file with the folders kept expanded.
const EXPANDED: &str = "lsp.expanded_folders";

/// What the keys can reach beside the field: a row, or a button of a row, of
/// the header or of the footer.
#[derive(Clone, Debug, PartialEq)]
enum Spot {
    FoldAll,
    Folder(PathBuf),
    FolderToggle(PathBuf),
    Server(ServerKey),
    /// View Logs, Restart Server, Stop or Start Server.
    ServerButton(ServerKey, usize),
    Install(PathBuf, Package),
    InstallAction(PathBuf, Package),
    /// Restart All Servers, Stop All Servers, Language Server Settings….
    Footer(usize),
}

impl Spot {
    /// The row it is or is on.
    fn row(&self) -> Option<Spot> {
        match self {
            Self::Folder(root) | Self::FolderToggle(root) => Some(Self::Folder(root.clone())),
            Self::Server(key) | Self::ServerButton(key, _) => Some(Self::Server(key.clone())),
            Self::Install(root, package) | Self::InstallAction(root, package) => {
                Some(Self::Install(root.clone(), *package))
            }
            Self::FoldAll | Self::Footer(_) => None,
        }
    }

    fn is_button(&self) -> bool {
        self.row().as_ref() != Some(self)
    }
}

/// The open panel.
pub(crate) struct LspPanel {
    /// The folder search field.
    query: Entity<InputState>,
    /// The folders that were on when it opened, listed first. A folder turned
    /// on or off later keeps its place, so no row moves under the pointer.
    first: Vec<PathBuf>,
    _query_changes: Subscription,
    /// `None` is the field.
    highlight: Option<Spot>,
    /// The row Tab came from, which Shift Tab goes back to.
    row: Option<Spot>,
    /// The rows last drawn, to find the nearest one when a row goes.
    rows: Vec<Spot>,
    scroll: ScrollHandle,
    /// What had the focus before the field took it.
    restore: Option<FocusHandle>,
    _tick: Task<()>,
}

/// A folder as the panel shows it.
struct Folder {
    name: String,
    root: PathBuf,
    /// The part of the name the search found.
    hit: Option<Range<usize>>,
    switch: Option<FolderSwitch>,
    language: Option<String>,
    servers: Vec<(ServerDef, ServerState)>,
    installs: Vec<InstallRow>,
}

impl Folder {
    fn can_fold(&self) -> bool {
        !self.servers.is_empty() || !self.installs.is_empty()
    }

    fn key(&self, def: &ServerDef) -> ServerKey {
        ServerKey {
            project_root: self.root.clone(),
            server: def.name.clone(),
        }
    }
}

struct Listing {
    /// The available folders the search leaves, those that were on when the
    /// panel opened first.
    folders: Vec<Folder>,
    /// Whether any folder with rows is open, the ones the search hides too;
    /// `None` when none has rows.
    any_open: Option<bool>,
}

fn urgency_color(urgency: Urgency) -> u32 {
    match urgency {
        Urgency::Failed => theme::DANGER,
        Urgency::Waiting => theme::WARNING,
        Urgency::Running => theme::SUCCESS,
        Urgency::Stopped => theme::SUBTLE,
    }
}

/// The state beside a server's name. A server of a folder that is on, not
/// started yet, is not stopped: the folder's scan starts it (`019`
/// Clarifications).
fn long_state(on: bool, state: &ServerState, now: Instant) -> String {
    match state {
        ServerState::Running { since, .. } => {
            let minutes = now.saturating_duration_since(*since).as_secs() / 60;
            if minutes == 0 {
                "Running \u{b7} less than a minute".into()
            } else {
                format!("Running \u{b7} {minutes} min")
            }
        }
        ServerState::Starting { .. } => "Starting\u{2026}".into(),
        ServerState::NotInstalled => "Not installed".into(),
        ServerState::Failed { reason } => format!("Failed: {reason}"),
        ServerState::Off if on => "Idle \u{b7} starts once the folder is read".into(),
        ServerState::Off | ServerState::Stopped => "Stopped".into(),
    }
}

/// The text before the icon while work runs: the first busy server's.
fn busy_text(states: &[(ServerKey, ServerState)]) -> Option<String> {
    states.iter().find_map(|(key, state)| match state {
        ServerState::Running {
            progress: Some(p), ..
        }
        | ServerState::Starting { progress: Some(p) } => Some(format!("{}: {p}", key.server)),
        ServerState::Starting { progress: None } => {
            Some(format!("Starting {}\u{2026}", key.server))
        }
        _ => None,
    })
}

/// A folder row's summary: "N of M running" and " · 1 starting", or why
/// nothing runs.
pub(crate) fn summary(switch: Option<FolderSwitch>, states: &[ServerState]) -> String {
    match switch {
        Some(FolderSwitch::NotTrusted) => "Not trusted".into(),
        _ if states.is_empty() => "No language server".into(),
        Some(FolderSwitch::On) => {
            let running = states.iter().filter(|s| s.is_running()).count();
            let starting = states.iter().filter(|s| s.is_busy()).count();
            let mut text = format!("{running} of {} running", states.len());
            if starting > 0 {
                text.push_str(&format!(" \u{b7} {starting} starting"));
            }
            text
        }
        _ => "Stopped".into(),
    }
}

/// What finds the folders of `text`; `None` shows them all.
fn matcher(text: &str) -> Option<Matcher> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let query = Query {
        text: text.to_owned(),
        match_case: false,
        whole_word: false,
        regex: false,
    };
    query.matcher().ok()
}

impl Shell {
    pub(crate) fn toggle_lsp_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lsp_panel.is_some() {
            self.close_lsp_panel(window, cx);
            return;
        }
        self.close_top_dropdowns(window, cx);
        let restore = window.focused(cx).or_else(|| Some(self.focus.clone()));
        let query = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search language servers by folder name")
        });
        let changes = cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.lsp_search_changed(cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        let mut first = self.available_roots();
        first.retain(|root| self.lsp_folder_on(root, cx));
        self.lsp_panel = Some(LspPanel {
            query,
            first,
            _query_changes: changes,
            highlight: None,
            row: None,
            rows: Vec::new(),
            scroll: ScrollHandle::new(),
            restore,
            _tick: tick,
        });
        self.lsp_scan_languages(cx);
        self.lsp_check_folder_packages(cx);
        cx.notify();
    }

    /// Closes the panel; the focus its field held goes back to where it was.
    pub(crate) fn close_lsp_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.lsp_panel.take() else {
            return;
        };
        if panel.query.focus_handle(cx).is_focused(window)
            && let Some(restore) = panel.restore
        {
            window.focus(&restore, cx);
        }
        cx.notify();
    }

    /// What the panel shows now.
    fn lsp_listing(&self, cx: &App) -> Listing {
        let text = self.lsp_panel.as_ref().map(|p| p.query.read(cx).value());
        let matcher = matcher(&text.unwrap_or_default());
        let lsp = self.lsp.read(cx);
        let mut listing = Listing {
            folders: Vec::new(),
            any_open: None,
        };
        for project in self.workspace.projects.iter().filter(|p| p.available) {
            let root = &project.root;
            let hit = matcher
                .as_ref()
                .map(|m| m.ranges(&project.name).into_iter().next());
            let folder = Folder {
                name: project.name.clone(),
                root: root.clone(),
                hit: hit.clone().flatten(),
                switch: lsp.plan(root).map(|plan| plan.state),
                language: lsp.language(root),
                servers: lsp.shown_servers(root),
                installs: self.lsp_install_rows(root, cx),
            };
            if folder.can_fold() {
                let open = self.lsp_expanded.contains(root);
                listing.any_open = Some(open || listing.any_open == Some(true));
            }
            if hit != Some(None) {
                listing.folders.push(folder);
            }
        }
        if let Some(panel) = &self.lsp_panel {
            let folders = &mut listing.folders;
            folders.sort_by_key(|f| !panel.first.contains(&f.root));
        }
        listing
    }

    /// The rows of `folders`, from top to bottom.
    fn lsp_rows(&self, folders: &[Folder]) -> Vec<Spot> {
        let mut rows = Vec::new();
        for folder in folders {
            rows.push(Spot::Folder(folder.root.clone()));
            if !self.lsp_expanded.contains(&folder.root) {
                continue;
            }
            let servers = folder.servers.iter();
            rows.extend(servers.map(|(def, _)| Spot::Server(folder.key(def))));
            let installs = folder.installs.iter();
            rows.extend(installs.map(|row| Spot::Install(folder.root.clone(), row.package)));
        }
        rows
    }

    /// Typing keeps the highlight while its row is still shown.
    fn lsp_search_changed(&mut self, cx: &mut Context<Self>) {
        let rows = self.lsp_rows(&self.lsp_listing(cx).folders);
        if let Some(panel) = &mut self.lsp_panel {
            if panel.row.as_ref().is_some_and(|row| !rows.contains(row)) {
                panel.highlight = None;
                panel.row = None;
            }
            panel.rows = rows;
        }
        cx.notify();
    }

    /// A highlight whose row went, with its folder or its server, goes to the
    /// row that was before it.
    fn lsp_keep_highlight(&mut self, folders: &[Folder]) {
        let rows = self.lsp_rows(folders);
        let Some(panel) = &mut self.lsp_panel else {
            return;
        };
        if let Some(row) = &panel.row
            && !rows.contains(row)
        {
            let at = panel.rows.iter().position(|r| r == row).unwrap_or(0);
            let before = panel.rows[..at].iter().rev().find(|r| rows.contains(r));
            panel.row = before.or(rows.first()).cloned();
            if !matches!(panel.highlight, Some(Spot::Footer(_))) {
                panel.highlight = panel.row.clone();
            }
        }
        panel.rows = rows;
    }

    /// Where Tab stops, in order: the field, the row and its buttons or else
    /// the fold button, and the footer.
    fn lsp_stops(&self, listing: &Listing) -> Vec<Option<Spot>> {
        let row = self.lsp_panel.as_ref().and_then(|p| p.row.clone());
        let mut stops = vec![None];
        match &row {
            Some(Spot::Folder(root)) => {
                stops.extend([row.clone(), Some(Spot::FolderToggle(root.clone()))]);
            }
            Some(Spot::Server(key)) => {
                stops.push(row.clone());
                stops.extend((0..3).map(|n| Some(Spot::ServerButton(key.clone(), n))));
            }
            Some(Spot::Install(root, package)) => {
                stops.push(row.clone());
                let rows = listing.folders.iter().filter(|f| f.root == *root);
                let mut rows = rows.flat_map(|f| &f.installs);
                if rows.any(|r| r.package == *package && r.action.is_some()) {
                    stops.push(Some(Spot::InstallAction(root.clone(), *package)));
                }
            }
            _ if listing.any_open.is_some() => stops.push(Some(Spot::FoldAll)),
            _ => {}
        }
        let first = if self.available_roots().is_empty() {
            2
        } else {
            0
        };
        stops.extend((first..3).map(|n| Some(Spot::Footer(n))));
        stops
    }

    /// Moves the highlight; its row is scrolled into view.
    fn lsp_mark(&mut self, spot: Option<Spot>, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.lsp_panel {
            // The footer remembers the row Tab came from.
            if !matches!(spot, Some(Spot::Footer(_))) {
                panel.row = spot.as_ref().and_then(Spot::row);
            }
            panel.highlight = spot;
            if let Some(at) = panel
                .rows
                .iter()
                .position(|r| Some(r) == panel.row.as_ref())
            {
                panel.scroll.scroll_to_item(at);
            }
        }
        cx.notify();
    }

    /// ↓ and ↑: the next row, or the field above the first one.
    fn lsp_step(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(panel) = &self.lsp_panel else {
            return;
        };
        let at = panel.row.as_ref();
        let at = at.and_then(|row| panel.rows.iter().position(|r| r == row));
        let next = match (at, down) {
            (None, true) => panel.rows.first(),
            (None, false) => None,
            (Some(at), true) => panel.rows.get(at + 1).or(panel.rows.get(at)),
            (Some(at), false) => at.checked_sub(1).and_then(|at| panel.rows.get(at)),
        };
        self.lsp_mark(next.cloned(), cx);
    }

    /// Tab and Shift Tab, around from the last button to the field.
    fn lsp_tab(&mut self, back: bool, cx: &mut Context<Self>) {
        let mut stops = self.lsp_stops(&self.lsp_listing(cx));
        let highlight = self.lsp_panel.as_ref().and_then(|p| p.highlight.as_ref());
        let at = stops.iter().position(|s| s.as_ref() == highlight);
        let step = if back { stops.len() - 1 } else { 1 };
        let next = (at.unwrap_or(0) + step) % stops.len();
        self.lsp_mark(stops.swap_remove(next), cx);
    }

    /// ← and → on a folder's row. Anywhere else they are not the panel's.
    fn lsp_arrow(&mut self, fold: bool, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.lsp_panel.as_ref();
        if let Some(Spot::Folder(root)) = panel.and_then(|p| p.highlight.clone()) {
            cx.stop_propagation();
            if self.lsp_can_fold(&root, cx) && self.lsp_expanded.contains(&root) == fold {
                self.lsp_fold(vec![root], fold, window, cx);
            }
        }
    }

    fn lsp_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        let spot = self.lsp_panel.as_ref().and_then(|p| p.highlight.clone());
        match keystroke.key.as_str() {
            "down" => self.lsp_step(true, cx),
            "up" => self.lsp_step(false, cx),
            "enter" => {
                if let Some(spot) = spot {
                    self.lsp_press(spot, window, cx);
                }
            }
            "space" => match spot.filter(Spot::is_button) {
                Some(spot) => self.lsp_press(spot, window, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A press on `spot`, with the pointer or a key.
    fn lsp_press(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        match spot {
            Spot::FoldAll => {
                if let Some(fold) = self.lsp_listing(cx).any_open {
                    let all = self.workspace.projects.iter();
                    let all = all.map(|p| p.root.clone()).collect();
                    self.lsp_fold(all, fold, window, cx);
                }
            }
            Spot::Folder(root) => {
                if self.lsp_can_fold(&root, cx) {
                    let fold = self.lsp_expanded.contains(&root);
                    self.lsp_fold(vec![root], fold, window, cx);
                }
            }
            Spot::FolderToggle(root) => {
                let on = self.lsp_folder_on(&root, cx);
                if !on {
                    self.lsp_make_way(&root, None, window, cx);
                }
                self.set_lsp_enabled(root, !on, window, cx);
            }
            Spot::ServerButton(key, 0) => {
                self.close_lsp_panel(window, cx);
                self.open_lsp_log(key, window, cx);
            }
            Spot::ServerButton(key, 1) => self.lsp_restart_server(key, window, cx),
            Spot::ServerButton(key, _) => self.lsp_stop_or_start(key, window, cx),
            Spot::InstallAction(root, package) => {
                let mut rows = self.lsp_install_rows(&root, cx).into_iter();
                let row = rows.find(|r| r.package == package);
                self.close_lsp_panel(window, cx);
                match row {
                    Some(row) if row.action == Some(RowAction::Install) => {
                        self.lsp_reoffer(&row, root, window, cx)
                    }
                    _ => self.open_lsp_settings(cx),
                }
            }
            Spot::Footer(0) => self.lsp_restart_all(cx),
            Spot::Footer(1) => self.lsp_stop_all(window, cx),
            Spot::Footer(_) => {
                self.close_lsp_panel(window, cx);
                self.open_lsp_settings(cx);
            }
            Spot::Server(_) | Spot::Install(..) => {}
        }
    }

    /// Expands the folders the workspace file names. Only when a workspace
    /// opens: later the window knows better (`083` R4).
    pub(crate) fn lsp_read_expanded(&mut self) {
        let value = self.settings.layer_value(Scope::Workspace, EXPANDED);
        self.lsp_expanded = self.workspace.expanded_from(value);
    }

    fn lsp_can_fold(&self, root: &Path, cx: &App) -> bool {
        !self.lsp.read(cx).shown_servers(root).is_empty()
            || !self.lsp_install_rows(root, cx).is_empty()
    }

    /// Folds or unfolds `folders`, and keeps that in the workspace file, if
    /// there is one.
    fn lsp_fold(
        &mut self,
        folders: Vec<PathBuf>,
        fold: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for root in folders {
            if fold {
                self.lsp_expanded.remove(&root);
            } else {
                self.lsp_expanded.insert(root);
            }
        }
        if let Some(value) = self.workspace.expanded_value(&self.lsp_expanded)
            && let Err(error) = self.settings.write(Scope::Workspace, EXPANDED, value)
        {
            // No server changes, so nothing is planned again as after other
            // settings (`083` R4).
            let text = format!("Could not save the setting: {error}");
            crate::toast::show(crate::toast::Toast::error(text), window, cx);
        }
        cx.notify();
    }

    /// Closes the panel when turning on `root`, or `server` in it, asks or
    /// offers something, which it would cover.
    fn lsp_make_way(
        &mut self,
        root: &Path,
        server: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offered = self.lsp_offer_missing(root, server, window, cx);
        if offered || !self.state.is_trusted(root).unwrap_or(false) {
            self.close_lsp_panel(window, cx);
        }
    }

    /// Restart Server: starts it, turning its folder on first when off.
    fn lsp_restart_server(&mut self, key: ServerKey, window: &mut Window, cx: &mut Context<Self>) {
        self.lsp_make_way(&key.project_root, Some(&key.server), window, cx);
        if self.lsp_folder_on(&key.project_root, cx) {
            self.lsp.update(cx, |lsp, cx| {
                lsp.registry.restart(&key);
                cx.notify();
            });
        } else {
            self.set_lsp_enabled(key.project_root, true, window, cx);
        }
    }

    /// Stop Server for this run, or Start Server (the folder turned on
    /// first when off, US1.13).
    fn lsp_stop_or_start(&mut self, key: ServerKey, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.lsp.read(cx).registry.state(&key);
        let live = state.is_running() || state.is_busy();
        if !live {
            self.lsp_make_way(&key.project_root, Some(&key.server), window, cx);
        }
        if !live && !self.lsp_folder_on(&key.project_root, cx) {
            self.set_lsp_enabled(key.project_root, true, window, cx);
            return;
        }
        self.lsp.update(cx, |lsp, cx| {
            if live {
                lsp.registry.stop(&key);
            } else {
                lsp.registry.start(&key);
            }
            cx.notify();
        });
    }

    fn lsp_restart_all(&mut self, cx: &mut Context<Self>) {
        let roots = self.available_roots();
        self.lsp.update(cx, |lsp, cx| {
            for root in roots {
                lsp.registry.restart_folder(&root);
            }
            cx.notify();
        });
    }

    fn lsp_stop_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for root in self.available_roots() {
            if self.lsp_folder_on(&root, cx) {
                self.set_lsp_enabled(root, false, window, cx);
            }
        }
        cx.notify();
    }

    fn available_roots(&self) -> Vec<PathBuf> {
        self.workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| p.root.clone())
            .collect()
    }

    /// The open panel over a layer that closes it on a click beside it.
    pub(crate) fn lsp_panel_overlay(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.lsp_panel.as_ref()?;
        let listing = self.lsp_listing(cx);
        self.lsp_keep_highlight(&listing.folders);
        let panel = self.lsp_panel.as_ref()?;
        // It stays inside a small window: the list gives way.
        let room = window.viewport_size().height - size(theme::QUICK_PICK_TOP + theme::SPACE_8);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("lsp-panel-dismiss")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.close_lsp_panel(window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::QUICK_PICK_TOP))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(render(self, panel, &listing, cx).max_h(room).test_support()),
                )
                .into_any_element(),
        )
    }
}

/// The status bar item: a spinner and what runs, the lightning icon and the
/// number of running servers (US1.4–5, US1.7).
pub(crate) fn item(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let lsp = shell.lsp.read(cx);
    let states = lsp.registry.states();
    let running = states.iter().filter(|(_, s)| s.is_running()).count();
    let busy = busy_text(&states);
    let failed = states
        .iter()
        .any(|(_, s)| matches!(s, ServerState::Failed { .. }));
    let tint = if failed {
        theme::DANGER
    } else if busy.is_some() {
        theme::WARNING
    } else if running > 0 {
        theme::SUCCESS
    } else {
        theme::SUBTLE
    };
    let open = shell.lsp_panel.is_some();
    let tip = format!(
        "{running} language servers running in {}",
        shell.workspace.name()
    );
    div()
        .id("status-lsp")
        .h(size(theme::STATUS_BAR_HEIGHT))
        .px(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .cursor_pointer()
        .when(open, |b| b.bg(color(theme::ELEVATED)))
        .aria_label(format!("Language servers: {tip}"))
        .children(busy.map(|text| {
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .child(spinning(
                    codicon(Codicon::Loading, theme::TEXT_SM, theme::WARNING),
                    "status-lsp-spinner",
                ))
                .child(
                    div()
                        .id("status-lsp-busy")
                        .text_color(color(theme::MUTED))
                        .aria_label(text.clone())
                        .child(text)
                        .test_support(),
                )
        }))
        .child(codicon(Codicon::SymbolEvent, LIGHTNING, tint))
        .child(
            div()
                .id("status-lsp-count")
                .aria_label(running.to_string())
                .child(running.to_string())
                .test_support(),
        )
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_lsp_panel(window, cx)))
        .test_support()
        .into_any_element()
}

fn render(
    shell: &Shell,
    panel: &LspPanel,
    listing: &Listing,
    cx: &mut Context<Shell>,
) -> Stateful<Div> {
    let marked = panel.highlight.as_ref();
    let empty = shell.available_roots().is_empty();
    let mut list = div()
        .id("lsp-panel-list")
        .role(Role::Tree)
        .aria_label(format!("Language servers of {}", shell.workspace.name()))
        .flex()
        .flex_col()
        .min_h_0()
        .max_h(size(LIST_MAX_HEIGHT))
        .pb(size(theme::SPACE_6))
        .overflow_y_scroll()
        .track_scroll(&panel.scroll);
    let now = Instant::now();
    for folder in &listing.folders {
        // Rows are children of the list itself, for its scroll handle.
        list = list.child(folder_row(shell, folder, marked, cx));
        if !shell.lsp_expanded.contains(&folder.root) {
            continue;
        }
        for (def, state) in &folder.servers {
            list = list.child(server_row(folder, def, state, now, marked, cx));
        }
        for row in &folder.installs {
            list = list.child(install_row(folder, row, marked, cx));
        }
    }
    if listing.folders.is_empty() && !empty {
        list = list.child(
            div()
                .id("lsp-search-none")
                .px(size(theme::SPACE_14))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child("No matching folders")
                .test_support(),
        );
    }
    let field = div()
        .id("lsp-search-box")
        .flex_1()
        .min_w_0()
        .h(size(theme::QUICK_PICK_INPUT_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(theme::PRIMARY))
        .child(
            Input::new(&panel.query)
                .id("lsp-search")
                .appearance(false)
                .px_0()
                .text_size(theme::text(theme::TEXT_BASE)),
        )
        .test_support();
    let footer = div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .px(size(theme::SPACE_8))
        .py(size(theme::SPACE_5))
        .border_t_1()
        .border_color(color(theme::BORDER))
        .text_size(theme::text(theme::TEXT_BRANCH))
        .text_color(color(theme::MUTED))
        .child(footer_button(
            "lsp-restart-all",
            "Restart All Servers",
            0,
            !empty,
            marked,
            cx,
        ))
        .child(footer_button(
            "lsp-stop-all",
            "Stop All Servers",
            1,
            !empty,
            marked,
            cx,
        ))
        .child(footer_button(
            "lsp-settings",
            "Language Server Settings\u{2026}",
            2,
            true,
            marked,
            cx,
        ))
        .child(div().flex_1())
        .child(key_cap("Esc", cx));
    div()
        .id("lsp-panel")
        .role(Role::Dialog)
        .aria_label("Language servers")
        // Clicks in the panel must not reach the layer under it.
        .occlude()
        .w(size(theme::QUICK_PICK_WIDTH))
        .flex()
        .flex_col()
        .bg(color(theme::PANEL))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .shadow_lg()
        .overflow_hidden()
        .text_size(theme::text(theme::TEXT_BASE))
        .whitespace_nowrap()
        // The field has these keys as actions, which come before key events.
        .capture_action(
            cx.listener(|this, _: &input::MoveLeft, window, cx| this.lsp_arrow(true, window, cx)),
        )
        .capture_action(
            cx.listener(|this, _: &input::MoveRight, window, cx| this.lsp_arrow(false, window, cx)),
        )
        .capture_action(cx.listener(|this, _: &input::IndentInline, _, cx| {
            cx.stop_propagation();
            this.lsp_tab(false, cx)
        }))
        .capture_action(cx.listener(|this, _: &input::OutdentInline, _, cx| {
            cx.stop_propagation();
            this.lsp_tab(true, cx)
        }))
        .capture_key_down(
            cx.listener(|this, event: &KeyDownEvent, window, cx| this.lsp_key(event, window, cx)),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .pt(size(theme::SPACE_6))
                .px(size(theme::SPACE_6))
                .pb(size(theme::SPACE_5))
                .child(field)
                .child(fold_all_button(listing.any_open, marked, cx)),
        )
        .child(
            div()
                .relative()
                .min_h_0()
                .flex()
                .flex_col()
                .child(list.test_support())
                .child(scrollbars::top_dropdown(&panel.scroll, cx)),
        )
        .child(footer)
}

/// Collapse All while any folder is open, else Expand All.
fn fold_all_button(
    any_open: Option<bool>,
    marked: Option<&Spot>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (id, label, glyph) = if any_open == Some(false) {
        ("lsp-expand", "Expand All", Codicon::ExpandAll)
    } else {
        ("lsp-collapse", "Collapse All", Codicon::CollapseAll)
    };
    let button = icon_button(id.into(), label, glyph, Spot::FoldAll, marked);
    if any_open.is_some() {
        press(button, Spot::FoldAll, cx)
    } else {
        button
            .opacity(theme::DISABLED_OPACITY)
            .test_support()
            .into_any_element()
    }
}

/// The outline of the button the keys marked.
fn outline(marked: Option<&Spot>, spot: &Spot) -> gpui_kit::Hsla {
    if marked == Some(spot) {
        color(theme::PRIMARY).into()
    } else {
        gpui_kit::transparent_black()
    }
}

/// A button that does what `spot` does.
fn press(button: Stateful<Div>, spot: Spot, cx: &mut Context<Shell>) -> AnyElement {
    button
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            // Not a click on the row, which folds it.
            cx.stop_propagation();
            this.lsp_press(spot.clone(), window, cx);
        }))
        .test_support()
        .into_any_element()
}

fn icon_button(
    id: String,
    label: &'static str,
    glyph: Codicon,
    spot: Spot,
    marked: Option<&Spot>,
) -> Stateful<Div> {
    div()
        .id(id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .border_1()
        .border_color(outline(marked, &spot))
        .hover(|b| b.bg(color(theme::BORDER_STRONG)))
        .role(Role::Button)
        .aria_label(label)
        .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
}

fn footer_button(
    id: &'static str,
    label: &'static str,
    n: usize,
    enabled: bool,
    marked: Option<&Spot>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let spot = Spot::Footer(n);
    let button = div()
        .id(id)
        .h(theme::room(
            theme::QUICK_PICK_FOOTER_BUTTON_HEIGHT,
            theme::TEXT_BASE,
        ))
        .px(size(theme::SPACE_6 - 1.))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_CHIP))
        .border_1()
        .border_color(outline(marked, &spot))
        .role(Role::Button)
        .aria_label(label)
        .child(label);
    if enabled {
        let button = button.hover(|s| {
            s.bg(color(theme::ELEVATED))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        });
        press(button, spot, cx)
    } else {
        button
            .opacity(theme::DISABLED_OPACITY)
            .test_support()
            .into_any_element()
    }
}

/// Stop, Start, Install or Settings at the end of a row.
fn text_button(
    id: String,
    label: &'static str,
    spot: &Spot,
    marked: Option<&Spot>,
) -> Stateful<Div> {
    let border = if marked == Some(spot) {
        theme::PRIMARY
    } else {
        theme::BORDER_STRONG
    };
    div()
        .id(id)
        .h(size(BUTTON_HEIGHT))
        .px(size(theme::SPACE_8))
        .flex_shrink_0()
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_CHIP))
        .border_1()
        .border_color(color(border))
        .text_size(theme::text(theme::TEXT_BRANCH))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .hover(|s| s.bg(color(theme::SELECTED)))
        .role(Role::Button)
        .child(label)
}

/// A row, lit under the pointer and while the highlight is on it.
fn row(id: String, height: f32, spot: &Spot, marked: Option<&Spot>) -> Stateful<Div> {
    let lit = marked.and_then(Spot::row).as_ref() == Some(spot);
    div()
        .id(id)
        .role(Role::TreeItem)
        .aria_selected(lit)
        .h(size(height))
        .flex_shrink_0()
        .mx(size(theme::SPACE_6))
        .pr(size(theme::SPACE_6))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_CHIP))
        .when(lit, |r| r.bg(color(theme::ELEVATED)))
        .hover(|r| r.bg(color(theme::ELEVATED)))
}

fn folder_row(
    shell: &Shell,
    folder: &Folder,
    marked: Option<&Spot>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let name = &folder.name;
    let spot = Spot::Folder(folder.root.clone());
    let folded = !shell.lsp_expanded.contains(&folder.root);
    let states: Vec<ServerState> = folder.servers.iter().map(|(_, s)| s.clone()).collect();
    let summary = summary(folder.switch, &states);
    let urgency = states.iter().map(ServerState::urgency).max();
    let urgency = urgency.unwrap_or(Urgency::Stopped);
    let action = if folder.switch == Some(FolderSwitch::On) {
        "Stop"
    } else {
        "Start"
    };
    let tip = format!("{action} the language servers of {name}");
    let toggle = Spot::FolderToggle(folder.root.clone());
    let hits: Vec<Range<usize>> = folder.hit.iter().cloned().collect();
    let element = row(
        format!("lsp-folder-{name}"),
        FOLDER_ROW_HEIGHT,
        &spot,
        marked,
    )
    .aria_label(name.clone())
    .mt(size(theme::SPACE_2))
    .pl(size(theme::SPACE_4))
    .child(
        div()
            .w(size(CHEVRON_SLOT))
            .flex_shrink_0()
            .flex()
            .justify_center()
            .children(folder.can_fold().then(|| {
                let chevron = if folded {
                    Codicon::ChevronRight
                } else {
                    Codicon::ChevronDown
                };
                codicon(chevron, theme::TEXT_MESSAGE, theme::MUTED)
            })),
    )
    .child(
        div()
            .min_w_0()
            .truncate()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .font_weight(FontWeight::SEMIBOLD)
            .child(highlighted(name, &hits)),
    )
    .children(folder.language.clone().map(|language| {
        div()
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(language)
    }))
    .child(div().flex_1())
    .child(
        div()
            .id(format!("lsp-folder-dot-{name}"))
            .flex_shrink_0()
            .aria_label(format!("{urgency:?}"))
            .child(dot(urgency_color(urgency), STATUS_DOT))
            .test_support(),
    )
    .child(
        div()
            .id(format!("lsp-folder-summary-{name}"))
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .aria_label(summary.clone())
            .child(summary)
            .test_support(),
    )
    .child(press(
        text_button(format!("lsp-folder-toggle-{name}"), action, &toggle, marked)
            .aria_label(tip.clone())
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
        toggle.clone(),
        cx,
    ));
    if folder.can_fold() {
        press(element.aria_expanded(!folded), spot, cx)
    } else {
        element.test_support().into_any_element()
    }
}

fn server_row(
    folder: &Folder,
    def: &ServerDef,
    state: &ServerState,
    now: Instant,
    marked: Option<&Spot>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let key = folder.key(def);
    let id = format!("{}-{}", folder.name, def.name);
    let spot = Spot::Server(key.clone());
    let lit = marked.and_then(Spot::row).as_ref() == Some(&spot);
    let on = folder.switch == Some(FolderSwitch::On);
    let text = long_state(on, state, now);
    let stopped = matches!(state, ServerState::Off | ServerState::Stopped);
    let (stop, stop_glyph) = if state.is_running() || state.is_busy() {
        ("Stop Server", Codicon::DebugStop)
    } else {
        ("Start Server", Codicon::Play)
    };
    // By path: two folders may have one name.
    let group = SharedString::from(format!("lsp-row-{}-{}", folder.root.display(), def.name));
    let buttons = [
        ("logs", "View Logs", Codicon::Output),
        ("restart", "Restart Server", Codicon::DebugRestart),
        ("stop", stop, stop_glyph),
    ];
    let buttons = buttons
        .into_iter()
        .enumerate()
        .map(|(n, (what, label, glyph))| {
            let spot = Spot::ServerButton(key.clone(), n);
            let button = icon_button(
                format!("lsp-{what}-{id}"),
                label,
                glyph,
                spot.clone(),
                marked,
            );
            press(button, spot, cx)
        });
    let buttons = div()
        .flex_shrink_0()
        .flex()
        .gap(size(theme::SPACE_2))
        .when(!lit, |b| b.invisible())
        .group_hover(group.clone(), |b| b.visible())
        .children(buttons);
    row(format!("lsp-server-{id}"), ROW_HEIGHT, &spot, marked)
        .group(group)
        .aria_label(def.name.clone())
        .pl(size(SERVER_INDENT))
        .child(dot(urgency_color(state.urgency()), STATUS_DOT))
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(if stopped {
                    theme::MUTED
                } else {
                    theme::FOREGROUND_BRIGHT
                }))
                .child(def.name.clone()),
        )
        .child(
            div()
                .id(format!("lsp-server-state-{id}"))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(text.clone())
                .child(text)
                .test_support(),
        )
        .child(buttons)
        .test_support()
        .into_any_element()
}

/// A known language of the folder that is not on the machine, and what
/// can be done about it (`053` FR-011).
fn install_row(
    folder: &Folder,
    install: &InstallRow,
    marked: Option<&Spot>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = format!("lsp-install-{}-{}", folder.name, install.package.name());
    let label = match install.action {
        Some(RowAction::Install) => Some("Install"),
        Some(RowAction::Settings) => Some("Settings"),
        None => None,
    };
    let spot = Spot::Install(folder.root.clone(), install.package);
    row(id.clone(), ROW_HEIGHT, &spot, marked)
        .aria_label(install.text.clone())
        .pl(size(SERVER_INDENT))
        .child(dot(theme::SUBTLE, STATUS_DOT))
        .child(
            div()
                .id(format!("{id}-text"))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(theme::MUTED))
                .aria_label(install.text.clone())
                .child(install.text.clone())
                .test_support(),
        )
        .children(label.map(|label| {
            let spot = Spot::InstallAction(folder.root.clone(), install.package);
            press(
                text_button(format!("{id}-action"), label, &spot, marked),
                spot,
                cx,
            )
        }))
        .test_support()
        .into_any_element()
}

#[cfg(test)]
pub(crate) mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;
    use serde_json::{Value, json};

    use super::*;
    use crate::edit_commands::tests::{press, type_in};
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{
        act, fake_only, is_on, open_lsp, open_off, received, turn_on, user_text, wait,
    };
    use crate::scrollbars::tests::{bounds, drag_scrolls};

    /// Nothing is ever written inside the folder (Clarifications 2026-12-18).
    fn folder_untouched(o: &Opened) {
        assert!(!o.proj().join(".coris").join("settings.json").exists());
    }

    fn open_a(cx: &mut TestAppContext, o: &Opened) {
        let path = o.proj().join("a.txt");
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
    }

    fn state(cx: &mut TestAppContext, o: &Opened) -> ServerState {
        let key = ServerKey {
            project_root: o.proj(),
            server: "fake".into(),
        };
        cx.update(|cx| o.shell.read(cx).lsp.read(cx).registry.state(&key))
    }

    fn wait_state(cx: &mut TestAppContext, o: &Opened, what: &str, f: fn(&ServerState) -> bool) {
        let shell = o.shell.clone();
        let key = ServerKey {
            project_root: o.proj(),
            server: "fake".into(),
        };
        wait(cx, what, move |cx| {
            cx.update(|cx| f(&shell.read(cx).lsp.read(cx).registry.state(&key)))
        });
    }

    fn open_panel(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "status-lsp");
        assert!(present(cx, o.window, "lsp-panel"));
    }

    /// The panel with every folder expanded, which is saved nowhere.
    pub(crate) fn open_expanded(cx: &mut TestAppContext, o: &Opened) {
        open_panel(cx, o);
        act(cx, o, |s, _, cx| {
            s.lsp_expanded = s.available_roots().into_iter().collect();
            cx.notify();
        });
    }

    /// Presses `what` (`logs`, `restart` or `stop`) of the server `row`,
    /// `<folder>-<server>`: it shows once the pointer is on the row.
    pub(crate) fn press_button(cx: &mut TestAppContext, o: &Opened, what: &str, row: &str) {
        let button = format!("lsp-{what}-{row}");
        let row = format!("lsp-server-{row}");
        with(cx, o.window, |w, cx| w.hover("lsp-search-box", cx));
        assert!(!visible(cx, o, &button), "{button} is hidden");
        with(cx, o.window, |w, cx| w.hover(row, cx));
        assert!(visible(cx, o, &button), "{button} shows");
        click(cx, o.window, &button);
    }

    fn visible(cx: &mut TestAppContext, o: &Opened, id: &str) -> bool {
        let id = id.to_owned();
        with(cx, o.window, |w, _| w.find(id).visible())
    }

    #[gpui_kit::test]
    fn off_folders_run_nothing_and_start_turns_one_on(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_off(cx, fake_only(), &script);
        open_a(cx, &o);
        assert_eq!(label(cx, o.window, "status-lsp-count"), "0");
        assert!(script.recorder.messages().is_empty(), "off: nothing runs");

        open_expanded(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert!(present(cx, o.window, "lsp-panel"), "it stays open");
        assert!(is_on(cx, &o));
        folder_untouched(&o);
        wait_state(cx, &o, "running", ServerState::is_running);
        assert_eq!(label(cx, o.window, "status-lsp-count"), "1");
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert!(!is_on(cx, &o));
        folder_untouched(&o);
        assert_eq!(state(cx, &o), ServerState::Off);
        received(cx, &script, "exit", 1);
    }

    /// US1 s1a: a repository's own settings cannot turn its servers on.
    #[gpui_kit::test]
    fn a_folders_own_file_cannot_turn_it_on(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_off(cx, fake_only(), &script);
        let dir = o.proj().join(".coris");
        let key = coris_settings::folder_key(&o.proj());
        let own = json!({ "lsp": { "enabled": true, "folders": { key: { "enabled": true } } } });
        crate::files::tests::write(&dir, "settings.json", &own.to_string());
        act(cx, &o, move |s, _, cx| {
            s.reload_settings_in(&coris_project::FsEvent::DirChanged(dir), cx)
        });
        open_a(cx, &o);
        open_expanded(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        assert!(script.recorder.messages().is_empty(), "nothing runs");
    }

    #[gpui_kit::test]
    fn an_untrusted_folder_asks_first_and_trusting_it_starts(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_lsp(cx, fake_only(), false, &script);
        let before = user_text(&o);
        open_a(cx, &o);
        assert!(script.recorder.messages().is_empty());
        open_expanded(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "Not trusted"
        );

        click(cx, o.window, "lsp-folder-toggle-proj");
        assert!(present(cx, o.window, "dialog-confirm"));
        assert!(!present(cx, o.window, "lsp-panel"), "it makes way");
        assert!(present(cx, o.window, "brings-list"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(user_text(&o), before, "Cancel writes nothing");
        assert!(script.recorder.messages().is_empty());

        open_expanded(cx, &o);
        click(cx, o.window, "lsp-folder-toggle-proj");
        click(cx, o.window, "dialog-confirm");
        let root = o.proj();
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&root).unwrap()));
        assert_eq!(user_text(&o), before, "the switch is not saved");
        folder_untouched(&o);
        wait_state(cx, &o, "running", ServerState::is_running);

        // Losing trust stops it.
        act(cx, &o, |s, w, cx| s.set_folder_trust(root, false, w, cx));
        assert_eq!(state(cx, &o), ServerState::Off);
        received(cx, &script, "exit", 1);
    }

    #[gpui_kit::test]
    fn server_rows_stop_start_and_show_failures(cx: &mut TestAppContext) {
        let script = Script {
            crash_on: Some("textDocument/didSave".into()),
            stderr: vec!["boom".into()],
            ..Default::default()
        };
        let o = open_lsp(cx, fake_only(), true, &script);
        let before = user_text(&o);
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);

        open_expanded(cx, &o);
        let state_text = "lsp-server-state-proj-fake";
        assert!(label(cx, o.window, state_text).starts_with("Running \u{b7} "));
        assert_eq!(label(cx, o.window, "lsp-folder-dot-proj"), "Running");
        assert_eq!(label(cx, o.window, "lsp-stop-proj-fake"), "Stop Server");
        press_button(cx, &o, "stop", "proj-fake");
        assert_eq!(state(cx, &o), ServerState::Stopped);
        assert_eq!(user_text(&o), before, "stopping a server writes nothing");
        folder_untouched(&o);
        assert_eq!(label(cx, o.window, state_text), "Stopped");
        assert_eq!(label(cx, o.window, "lsp-folder-dot-proj"), "Stopped");
        assert_eq!(label(cx, o.window, "lsp-stop-proj-fake"), "Start Server");
        press_button(cx, &o, "stop", "proj-fake");
        wait_state(cx, &o, "running again", ServerState::is_running);
        assert!(present(cx, o.window, "lsp-panel"), "all this keeps it open");

        // Two crashes: restarted once, then failed with the reason.
        for n in 1..=2 {
            act(cx, &o, |s, _, cx| s.save_active(cx));
            if n == 1 {
                received(cx, &script, "initialize", 3);
                wait_state(cx, &o, "restarted", ServerState::is_running);
            }
        }
        wait_state(cx, &o, "failed", |s| {
            matches!(s, ServerState::Failed { .. })
        });
        assert_eq!(label(cx, o.window, "lsp-folder-dot-proj"), "Failed");
        let text = label(cx, o.window, state_text);
        assert!(
            text.starts_with("Failed: ") && text.contains("boom"),
            "{text}"
        );
        let row = bounds(cx, o.window, "lsp-server-proj-fake");
        assert!(bounds(cx, o.window, state_text).right() <= row.right());
        press_button(cx, &o, "restart", "proj-fake");
        wait_state(cx, &o, "restarted from the panel", ServerState::is_running);
        assert!(present(cx, o.window, "lsp-panel"));
    }

    #[gpui_kit::test]
    fn a_panel_taller_than_the_window_scrolls_its_folders(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let mut workspace = coris_workspace::Workspace::single(o.proj());
        for i in 0..40 {
            let folder = o.dir.path().join(format!("folder-{i:02}"));
            std::fs::create_dir_all(&folder).unwrap();
            workspace.add_folder(folder).unwrap();
        }
        act(cx, &o, |s, w, cx| s.open_workspace(workspace, w, cx));
        open_panel(cx, &o);
        let window = with(cx, o.window, |w, _| w.viewport_size());
        let panel = bounds(cx, o.window, "lsp-panel");
        assert!(panel.top() >= gpui_kit::px(0.) && panel.bottom() <= window.height);
        // The footer stays in the panel; the last folder is below the fold.
        assert!(bounds(cx, o.window, "lsp-settings").bottom() <= panel.bottom());
        let folders = bounds(cx, o.window, "lsp-panel-list");
        assert!(bounds(cx, o.window, "lsp-folder-folder-39").top() > folders.bottom());
        let delta =
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-5000.)));
        with(cx, o.window, |w, cx| w.scroll("lsp-panel-list", delta, cx));
        assert!(bounds(cx, o.window, "lsp-folder-folder-39").bottom() <= folders.bottom());
        assert!(
            present(cx, o.window, "lsp-panel"),
            "scrolling keeps it open"
        );
    }

    #[gpui_kit::test]
    fn the_panel_searches_and_folds_its_folders(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let mut workspace = coris_workspace::Workspace::single(o.proj());
        let web = o.dir.path().join("web");
        std::fs::create_dir_all(&web).unwrap();
        workspace.add_folder(web).unwrap();
        act(cx, &o, |s, w, cx| s.open_workspace(workspace, w, cx));
        turn_on(cx, &o);
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        let before = with(cx, o.window, |w, cx| w.focused(cx));

        // Opening focuses the field; typing keeps the folders that match.
        open_expanded(cx, &o);
        with(cx, o.window, |w, cx| w.input("WE", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "lsp-folder-web"));
        assert!(!present(cx, o.window, "lsp-folder-proj"));
        with(cx, o.window, |w, cx| w.input("x", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "lsp-search-none"));
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert!(!present(cx, o.window, "lsp-panel"));
        assert_eq!(with(cx, o.window, |w, cx| w.focused(cx)), before);

        // A folder's row folds it, and the panel keeps that when it reopens.
        open_expanded(cx, &o);
        assert!(present(cx, o.window, "lsp-folder-proj"), "a new search");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-folder-proj");
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-panel-dismiss");
        open_panel(cx, &o);
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));

        // The button beside the field does it for every folder.
        click(cx, o.window, "lsp-expand");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-collapse");
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));

        // Stop on a folded row stops the servers and does not unfold it.
        click(cx, o.window, "lsp-folder-toggle-proj");
        assert_eq!(state(cx, &o), ServerState::Off);
        assert!(present(cx, o.window, "lsp-expand"));
    }

    #[gpui_kit::test]
    fn start_in_the_panel_runs_the_folders_servers_with_no_file_open(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_off(cx, fake_only(), &script);
        open_expanded(cx, &o);
        assert_eq!(label(cx, o.window, "lsp-folder-summary-proj"), "Stopped");
        click(cx, o.window, "lsp-folder-toggle-proj");
        wait_state(cx, &o, "running", ServerState::is_running);
        assert!(script.recorder.with("textDocument/didOpen").is_empty());
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
    }

    #[gpui_kit::test]
    fn a_folder_that_is_on_runs_its_servers_before_any_file_opens(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        // `proj` has `a.txt`: the fake starts without a file open.
        wait_state(cx, &o, "running", ServerState::is_running);
        open_expanded(cx, &o);
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "1 of 1 running"
        );
        press_button(cx, &o, "stop", "proj-fake");
        wait_state(cx, &o, "stopped", |s| *s == ServerState::Stopped);
        // Stopped for this run, it stays stopped when the plan comes again.
        act(cx, &o, |s, _, cx| s.refresh_lsp(cx));
        assert_eq!(label(cx, o.window, "lsp-server-state-proj-fake"), "Stopped");
        assert_eq!(
            label(cx, o.window, "lsp-folder-summary-proj"),
            "0 of 1 running"
        );
    }

    #[gpui_kit::test]
    fn escape_a_click_outside_and_the_item_close_the_panel(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        open_expanded(cx, &o);
        click(cx, o.window, "lsp-panel-dismiss");
        assert!(!present(cx, o.window, "lsp-panel"));
        open_expanded(cx, &o);
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert!(!present(cx, o.window, "lsp-panel"));
        open_expanded(cx, &o);
        click(cx, o.window, "status-lsp");
        assert!(!present(cx, o.window, "lsp-panel"));
    }

    #[gpui_kit::test]
    fn view_logs_opens_the_log_in_a_tab(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        open_a(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        open_expanded(cx, &o);
        press_button(cx, &o, "logs", "proj-fake");
        assert!(!present(cx, o.window, "lsp-panel"));
        let (name, text) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let editors = shell.editors.read(cx);
            let doc = editors.docs().last().unwrap();
            (
                doc.path.file_name().unwrap().to_string_lossy().into_owned(),
                doc.state.read(cx).value().to_string(),
            )
        });
        assert_eq!(name, "fake (proj) log");
        assert!(text.contains("initialize"), "{text}");
    }

    #[gpui_kit::test]
    fn the_palette_turns_folders_on_and_off(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_off(cx, fake_only(), &script);
        let commands = cx.update(|cx| o.shell.read(cx).lsp_commands());
        let titles: Vec<&str> = commands.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Language servers: turn on for proj",
                "Language servers: turn off for proj",
                "Language servers: restart for proj"
            ]
        );
        let on = commands[0].0.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.run_lsp_command(&on, w, cx))
        });
        assert!(is_on(cx, &o));
        folder_untouched(&o);
        let off = commands[1].0.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.run_lsp_command(&off, w, cx))
        });
        assert!(!is_on(cx, &o));
        folder_untouched(&o);
    }

    #[test]
    fn summaries_read_as_the_design() {
        let running = ServerState::Running {
            since: Instant::now(),
            progress: None,
        };
        let starting = ServerState::Starting { progress: None };
        let on = Some(FolderSwitch::On);
        assert_eq!(
            summary(on, &[running.clone(), starting]),
            "1 of 2 running \u{b7} 1 starting"
        );
        assert_eq!(summary(Some(FolderSwitch::Off), &[running]), "Stopped");
        assert_eq!(summary(on, &[]), "No language server");
        assert_eq!(summary(Some(FolderSwitch::NotTrusted), &[]), "Not trusted");
        assert_eq!(
            long_state(
                true,
                &ServerState::Failed { reason: "x".into() },
                Instant::now()
            ),
            "Failed: x"
        );
        let off = |on| long_state(on, &ServerState::Off, Instant::now());
        assert_eq!(off(true), "Idle \u{b7} starts once the folder is read");
        assert_eq!(off(false), "Stopped");
    }

    /// `proj`, on, with `names` beside it, in a workspace of its own.
    fn with_folders(cx: &mut TestAppContext, names: &[&str], script: &Script) -> Opened {
        let o = open_lsp(cx, fake_only(), true, script);
        let mut workspace = coris_workspace::Workspace::single(o.proj());
        for name in names {
            let folder = o.dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            workspace.add_folder(folder).unwrap();
        }
        act(cx, &o, |s, w, cx| s.open_workspace(workspace, w, cx));
        turn_on(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        o
    }

    /// The highlight, short: `proj`, `proj!` for its button, `fake`,
    /// `fake!0`, `fold`, `foot0`; empty for the field.
    fn mark(cx: &mut TestAppContext, o: &Opened) -> String {
        let name = |p: &Path| p.file_name().unwrap().to_string_lossy().into_owned();
        with(cx, o.window, |_, _| {});
        cx.update(|cx| {
            let panel = o.shell.read(cx).lsp_panel.as_ref().unwrap();
            match &panel.highlight {
                None => String::new(),
                Some(Spot::FoldAll) => "fold".into(),
                Some(Spot::Folder(root)) => name(root),
                Some(Spot::FolderToggle(root)) => format!("{}!", name(root)),
                Some(Spot::Server(key)) => key.server.clone(),
                Some(Spot::ServerButton(key, n)) => format!("{}!{n}", key.server),
                Some(Spot::Install(_, package)) => package.name().into(),
                Some(Spot::InstallAction(_, package)) => format!("{}!", package.name()),
                Some(Spot::Footer(n)) => format!("foot{n}"),
            }
        })
    }

    /// Presses each key and gives the highlight after it.
    fn marks(cx: &mut TestAppContext, o: &Opened, keys: &str) -> Vec<String> {
        keys.split(' ')
            .map(|key| {
                press(cx, o, key);
                mark(cx, o)
            })
            .collect()
    }

    fn query(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let panel = o.shell.read(cx).lsp_panel.as_ref().unwrap();
            panel.query.read(cx).value().to_string()
        })
    }

    #[gpui_kit::test]
    fn the_panel_opens_at_the_top_centre(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        open_expanded(cx, &o);
        let panel = bounds(cx, o.window, "lsp-panel");
        let window = with(cx, o.window, |w, _| w.viewport_size());
        assert_eq!(panel.top(), gpui_kit::px(theme::QUICK_PICK_TOP));
        assert_eq!(panel.size.width, gpui_kit::px(theme::QUICK_PICK_WIDTH));
        assert_eq!(panel.center().x, window.width / 2.);
        for (id, height) in [("lsp-folder-proj", 28.), ("lsp-server-proj-fake", 26.)] {
            assert_eq!(bounds(cx, o.window, id).size.height, gpui_kit::px(height));
        }
        let (role, expanded) = with(cx, o.window, |w, _| {
            let row = w.find("lsp-folder-proj");
            (row.role(), row.expanded())
        });
        assert_eq!((role, expanded), (Some(Role::TreeItem), Some(true)));
    }

    #[gpui_kit::test]
    fn one_dropdown_shows_at_a_time_and_the_focus_goes_back(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        open_a(cx, &o);
        let before = with(cx, o.window, |w, cx| w.focused(cx));
        assert!(before.is_some());
        type Open = fn(&mut Shell, &mut Window, &mut Context<Shell>);
        let dropdowns: [(&str, Open); 3] = [
            ("lsp-panel", |s, w, cx| s.toggle_lsp_panel(w, cx)),
            ("quick-pick", |s, w, cx| s.open_palette_files(w, cx)),
            ("theme-picker", |s, w, cx| s.open_theme_picker(w, cx)),
        ];
        for (first, open_first) in dropdowns {
            for (second, open_second) in dropdowns {
                if first == second {
                    continue;
                }
                act(cx, &o, open_first);
                assert!(present(cx, o.window, first));
                act(cx, &o, open_second);
                assert!(present(cx, o.window, second));
                assert!(!present(cx, o.window, first), "{second} closes {first}");
                press(cx, &o, "escape");
                assert!(!present(cx, o.window, second));
                let after = with(cx, o.window, |w, cx| w.focused(cx));
                assert_eq!(after, before, "{first}, {second}");
            }
        }
    }

    #[gpui_kit::test]
    fn a_state_change_keeps_the_scroll_the_search_and_the_highlight(cx: &mut TestAppContext) {
        let names: Vec<String> = (0..40).map(|i| format!("proj-{i:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let o = with_folders(cx, &names, &Script::default());
        open_expanded(cx, &o);
        drag_scrolls(cx, o.window, "lsp-panel-list", "lsp-folder-proj");
        assert!(present(cx, o.window, "lsp-panel"), "dragging keeps it open");
        type_in(cx, &o, "pro");
        assert_eq!(query(cx, &o), "pro", "and leaves the focus in the field");
        marks(cx, &o, "down down");
        let place = bounds(cx, o.window, "lsp-folder-proj");
        act(cx, &o, |s, _, cx| {
            let key = ServerKey {
                project_root: s.workspace.projects[0].root.clone(),
                server: "fake".into(),
            };
            s.lsp.update(cx, |lsp, cx| {
                lsp.registry.stop(&key);
                cx.notify();
            })
        });
        assert_eq!(label(cx, o.window, "lsp-folder-dot-proj"), "Stopped");
        assert_eq!(bounds(cx, o.window, "lsp-folder-proj"), place);
        assert_eq!((mark(cx, &o), query(cx, &o)), ("fake".into(), "pro".into()));
    }

    #[gpui_kit::test]
    fn stop_all_stops_the_folders_a_search_hides(cx: &mut TestAppContext) {
        let o = with_folders(cx, &["web"], &Script::default());
        open_expanded(cx, &o);
        type_in(cx, &o, "web");
        assert!(!present(cx, o.window, "lsp-folder-proj"));
        click(cx, o.window, "lsp-stop-all");
        assert_eq!(state(cx, &o), ServerState::Off);
        assert!(present(cx, o.window, "lsp-panel"));
    }

    #[gpui_kit::test]
    fn without_folders_only_the_settings_can_be_pressed(cx: &mut TestAppContext) {
        let o = with_folders(cx, &["web"], &Script::default());
        open_expanded(cx, &o);
        // The rows follow a folder that leaves, and so does the highlight.
        let web = o.dir.path().join("web").canonicalize().unwrap();
        act(cx, &o, |s, _, cx| {
            s.lsp_mark(Some(Spot::Folder(web.clone())), cx)
        });
        act(cx, &o, move |s, _, cx| {
            s.workspace.projects.retain(|p| p.root != web);
            cx.notify();
        });
        assert!(!present(cx, o.window, "lsp-folder-web"));
        assert_eq!(mark(cx, &o), "fake", "the row before it");
        act(cx, &o, |s, _, cx| {
            s.workspace.projects.clear();
            cx.notify();
        });
        assert_eq!(mark(cx, &o), "");
        assert!(!present(cx, o.window, "lsp-search-none"));
        assert_eq!(marks(cx, &o, "tab tab"), ["foot2", ""]);
        for id in ["lsp-collapse", "lsp-restart-all", "lsp-stop-all"] {
            click(cx, o.window, id);
        }
        assert!(present(cx, o.window, "lsp-panel"));
        click(cx, o.window, "lsp-settings");
        assert!(!present(cx, o.window, "lsp-panel"));
        assert!(cx.update(|cx| o.shell.read(cx).settings_section
            == crate::settings_view::SettingsSection::LanguageServers));
    }

    #[test]
    fn a_search_finds_and_marks_part_of_a_name() {
        let find = |text: &str, name: &str| {
            let found = matcher(text).expect("text to find").ranges(name);
            found.into_iter().next().map(|r| name[r].to_owned())
        };
        assert_eq!(find(" PAY ", "payments").as_deref(), Some("pay"));
        assert_eq!(find("ments", "payments").as_deref(), Some("ments"));
        assert_eq!(find("đơn", "ĐƠN-hàng").as_deref(), Some("ĐƠN"));
        assert_eq!(find("a.c", "abc"), None, "not an expression");
        assert!(matcher("  ").is_none(), "every folder");
    }

    #[gpui_kit::test]
    fn the_keys_reach_every_row_and_button(cx: &mut TestAppContext) {
        let o = with_folders(cx, &["web"], &Script::default());
        // `web` stays folded: it has no rows of its own here.
        let proj = o.proj();
        act(cx, &o, |s, w, cx| s.lsp_fold(vec![proj], false, w, cx));
        open_panel(cx, &o);
        assert_eq!(
            marks(cx, &o, "down down down down up up up up"),
            ["proj", "fake", "web", "web", "fake", "proj", "", ""]
        );
        assert_eq!(
            marks(cx, &o, "tab tab tab tab tab shift-tab"),
            ["fold", "foot0", "foot1", "foot2", "", "foot2"]
        );
        press(cx, &o, "tab");
        assert_eq!(
            marks(cx, &o, "down down tab tab tab tab shift-tab shift-tab"),
            [
                "proj", "fake", "fake!0", "fake!1", "fake!2", "foot0", "fake!2", "fake!1"
            ]
        );
        assert!(visible(cx, &o, "lsp-stop-proj-fake"), "shown by the keys");
        assert_eq!(
            marks(cx, &o, "up tab tab shift-tab shift-tab shift-tab"),
            ["proj", "proj!", "foot0", "proj!", "proj", ""]
        );
    }

    #[gpui_kit::test]
    fn the_keys_press_fold_and_go_on_typing(cx: &mut TestAppContext) {
        let o = with_folders(cx, &["web"], &Script::default());
        open_expanded(cx, &o);
        // In the field the arrows move the caret and Space types.
        type_in(cx, &o, "rj");
        press(cx, &o, "left");
        type_in(cx, &o, "o");
        assert_eq!(query(cx, &o), "roj");
        // On a folder they fold it; Enter does both.
        press(cx, &o, "down");
        for (key, open) in [
            ("right", true),
            ("left", false),
            ("left", false),
            ("right", true),
            ("enter", false),
            ("enter", true),
        ] {
            press(cx, &o, key);
            let shown = present(cx, o.window, "lsp-server-proj-fake");
            assert_eq!((shown, mark(cx, &o)), (open, "proj".to_owned()), "{key}");
        }
        // Space and Enter press the marked button.
        assert_eq!(marks(cx, &o, "down tab tab tab")[3], "fake!2");
        press(cx, &o, "space");
        assert_eq!(state(cx, &o), ServerState::Stopped);
        press(cx, &o, "enter");
        wait_state(cx, &o, "running", ServerState::is_running);
        assert_eq!(query(cx, &o), "roj");
        // A letter filters from anywhere; the highlight stays with its row.
        press(cx, &o, "end");
        press(cx, &o, "backspace");
        assert_eq!(
            (query(cx, &o), mark(cx, &o)),
            ("ro".into(), "fake!2".into())
        );
        type_in(cx, &o, "x");
        assert!(present(cx, o.window, "lsp-search-none"));
        assert_eq!(mark(cx, &o), "", "its row is gone");
        // Enter on Collapse All.
        for _ in 0..3 {
            press(cx, &o, "backspace");
        }
        assert_eq!(marks(cx, &o, "tab enter"), ["fold", "fold"]);
        assert!(!present(cx, o.window, "lsp-server-proj-fake"));
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
    }

    #[gpui_kit::test]
    fn the_highlight_is_scrolled_into_view(cx: &mut TestAppContext) {
        let names: Vec<String> = (0..40).map(|i| format!("folder-{i:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let o = with_folders(cx, &names, &Script::default());
        open_panel(cx, &o);
        for _ in 0..41 {
            press(cx, &o, "down");
        }
        assert_eq!(mark(cx, &o), "folder-39");
        let list = bounds(cx, o.window, "lsp-panel-list");
        let row = bounds(cx, o.window, "lsp-folder-folder-39");
        assert!(row.top() >= list.top() && row.bottom() <= list.bottom());
    }

    /// `proj` and `infra` in the workspace file `ws.json`, open.
    fn saved(cx: &mut TestAppContext) -> (Opened, PathBuf) {
        let o = with_folders(cx, &["infra"], &Script::default());
        let file = o.dir.path().join("ws.json");
        let path = file.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.save_workspace_as(path, w, cx))
        });
        (o, file.canonicalize().unwrap())
    }

    fn read(file: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    fn reopen(cx: &mut TestAppContext, o: &Opened, file: &Path) {
        let workspace = coris_workspace::Workspace::open_file(file).unwrap();
        act(cx, o, |s, w, cx| s.open_workspace(workspace, w, cx));
    }

    fn expanded(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            let set = &o.shell.read(cx).lsp_expanded;
            let names = set.iter().map(|p| p.file_name().unwrap().to_string_lossy());
            let mut names: Vec<String> = names.map(Into::into).collect();
            names.sort();
            names
        })
    }

    /// The folders that are on come first, each part in the workspace's order;
    /// all start collapsed.
    #[gpui_kit::test]
    fn folders_that_are_on_come_first(cx: &mut TestAppContext) {
        let o = with_folders(cx, &["api", "web"], &Script::default());
        let shown = |cx: &mut TestAppContext| -> Vec<String> {
            cx.update(|cx| {
                let folders = o.shell.read(cx).lsp_listing(cx).folders;
                folders.into_iter().map(|f| f.name).collect()
            })
        };
        let switch = |cx: &mut TestAppContext, at: usize, on: bool| {
            act(cx, &o, |s, w, cx| {
                let root = s.workspace.projects[at].root.clone();
                s.state.set_trusted(&root, true).unwrap();
                s.set_lsp_enabled(root, on, w, cx);
            })
        };
        switch(cx, 0, false);
        switch(cx, 2, true);
        open_panel(cx, &o);
        assert_eq!(shown(cx), ["web", "proj", "api"]);
        for server in ["lsp-server-web-fake", "lsp-server-proj-fake"] {
            assert!(!present(cx, o.window, server), "{server} is folded away");
        }
        let top = |cx: &mut TestAppContext, id: &str| bounds(cx, o.window, id).top();
        assert!(top(cx, "lsp-folder-web") < top(cx, "lsp-folder-proj"));
        assert_eq!(marks(cx, &o, "down down"), ["web", "proj"], "the keys too");

        // Turned on in the open panel, a folder keeps its place until it
        // opens again.
        switch(cx, 1, true);
        assert_eq!(shown(cx), ["web", "proj", "api"]);
        type_in(cx, &o, "p");
        assert_eq!(shown(cx), ["proj", "api"]);
        click(cx, o.window, "lsp-panel-dismiss");
        open_panel(cx, &o);
        assert_eq!(shown(cx), ["api", "web", "proj"]);
    }

    #[gpui_kit::test]
    fn the_workspace_file_keeps_the_expanded_folders(cx: &mut TestAppContext) {
        let (o, file) = saved(cx);
        let mut before = read(&file);
        before["settings"] = json!({ "lsp": { "enabled": true }, "editor": { "word_wrap": true } });
        std::fs::write(&file, before.to_string()).unwrap();
        reopen(cx, &o, &file);
        turn_on(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        assert!(expanded(cx, &o).is_empty(), "folders start collapsed");

        open_panel(cx, &o);
        click(cx, o.window, "lsp-folder-proj");
        let mut expected = before.clone();
        expected["settings"]["lsp"]["expanded_folders"] = json!(["proj"]);
        assert_eq!(read(&file), expected, "at once, and nothing else changes");
        // Collapse All and Expand All act on the folders a search hides too.
        type_in(cx, &o, "proj");
        assert!(present(cx, o.window, "lsp-server-proj-fake"));
        click(cx, o.window, "lsp-collapse");
        assert_eq!(
            read(&file)["settings"]["lsp"]["expanded_folders"],
            json!([])
        );
        click(cx, o.window, "lsp-expand");
        assert_eq!(
            read(&file)["settings"]["lsp"]["expanded_folders"],
            json!(["proj", "infra"])
        );
        click(cx, o.window, "lsp-panel-dismiss");

        reopen(cx, &o, &file);
        assert_eq!(expanded(cx, &o), ["infra", "proj"]);
        // Saved elsewhere, it keeps what is shown, for the new place.
        let sub = o.dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let path = sub.join("other.json");
        let other = path.clone();
        act(cx, &o, move |s, w, cx| {
            assert!(s.save_workspace_as(path, w, cx))
        });
        assert_eq!(expanded(cx, &o), ["infra", "proj"]);
        act(cx, &o, |s, _, _| s.lsp_expanded.clear());
        reopen(cx, &o, &other);
        assert_eq!(expanded(cx, &o), ["infra", "proj"]);
    }

    #[gpui_kit::test]
    fn a_new_window_starts_with_the_files_expanded_folders(cx: &mut TestAppContext) {
        let (o, file) = saved(cx);
        open_panel(cx, &o);
        click(cx, o.window, "lsp-folder-proj");
        let workspace = coris_workspace::Workspace::open_file(&file).unwrap();
        let boot = crate::startup::Boot::for_test(workspace, &o.dir.path().join("user"));
        let (_, second) =
            crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let shown = cx.update(|cx| second.read(cx).lsp_expanded.clone());
        assert_eq!(shown, [o.proj()].into());
    }

    #[gpui_kit::test]
    fn without_a_file_folding_lasts_for_the_window(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        wait_state(cx, &o, "running", ServerState::is_running);
        let before = user_text(&o);
        open_panel(cx, &o);
        click(cx, o.window, "lsp-folder-proj");
        assert_eq!(expanded(cx, &o), ["proj"]);
        assert_eq!(user_text(&o), before);
        folder_untouched(&o);
        assert!(with(cx, o.window, |w, cx| crate::toast::texts(w, cx)).is_empty());
        // A second folder makes it Untitled; what is shown stays.
        let web = o.dir.path().join("web");
        std::fs::create_dir_all(&web).unwrap();
        act(cx, &o, move |s, w, cx| s.add_folder(web, w, cx));
        assert!(cx.update(|cx| o.shell.read(cx).workspace.untitled));
        assert_eq!(expanded(cx, &o), ["proj"]);
        act(cx, &o, |s, w, cx| {
            let web = s.workspace.projects[1].root.clone();
            s.lsp_fold(vec![web], false, w, cx)
        });
        let file = cx.update(|cx| o.shell.read(cx).workspace.file.clone().unwrap());
        let list = read(&file)["settings"]["lsp"]["expanded_folders"].clone();
        assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
    }

    #[gpui_kit::test]
    fn a_file_that_cannot_be_written_is_left_and_named(cx: &mut TestAppContext) {
        let (o, file) = saved(cx);
        open_panel(cx, &o);
        let good = std::fs::read_to_string(&file).unwrap();
        let writable = std::fs::metadata(&file).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&file, read_only).unwrap();
        click(cx, o.window, "lsp-folder-proj");
        assert_eq!(expanded(cx, &o), ["proj"]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), good);
        let toasts = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
        assert!(toasts.iter().any(|t| t.contains("ws.json")), "{toasts:?}");
        std::fs::set_permissions(&file, writable).unwrap();

        std::fs::write(&file, "{ not json").unwrap();
        click(cx, o.window, "lsp-folder-proj");
        assert!(!present(cx, o.window, "lsp-server-proj-fake"), "it folds");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        let toasts = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
        assert!(
            toasts.iter().any(|t| t.contains("ws.json")),
            "names the file: {toasts:?}"
        );
    }
}
