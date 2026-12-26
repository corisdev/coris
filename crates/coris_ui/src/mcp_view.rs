//! Settings › MCP servers (`051`; `SettingsMcp.dc.html` @ `78be485`): the
//! servers of every level with their status and switch, the selected
//! server's tools, agents and entry, its log, Uninstall and trust. The
//! merging, trust keys, probing and launching live in `coris_agent::mcp`;
//! this module reads the settings layers, keeps what the probes found and
//! renders it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coris_agent::CommandLookup;
use coris_agent::mcp::{
    self, Layer, Level, ProbeResult, ProbeState, Server, ServerEntry, Status, trust_key,
};
use coris_settings::Scope;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use serde_json::Value;

use crate::Shell;
use crate::git_settings_view::caption;
use crate::icons::{Codicon, codicon};
use crate::settings_view::{SettingsSection, short_path};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};

const KEY: &str = "mcp.servers";
/// The lines of a log kept (data-model.md `Probe`).
const LOG_LINES: usize = 500;

/// Starts a server, lists its tools and stops it; blocking. A field so
/// tests answer without starting anything.
pub(crate) type Prober = Arc<
    dyn Fn(&Server, &Path, &[(OsString, OsString)], &CommandLookup) -> ProbeResult + Send + Sync,
>;

/// What the probes found, by trust key, for the life of the window.
pub(crate) struct McpModel {
    pub probes: HashMap<String, ProbeState>,
    pub logs: HashMap<String, Vec<String>>,
    running: HashSet<String>,
    pub prober: Prober,
}

impl Default for McpModel {
    fn default() -> Self {
        Self {
            probes: HashMap::new(),
            logs: HashMap::new(),
            running: HashSet::new(),
            prober: Arc::new(|server, cwd, env, lookup| {
                mcp::probe(server, cwd, env, lookup, mcp::PROBE_TIMEOUT)
            }),
        }
    }
}

/// The page's own state: the selected row (by trust key), the open log,
/// and where the last Add saved.
#[derive(Default)]
pub(crate) struct McpPage {
    pub selected: Option<String>,
    pub output: bool,
    pub saved: Option<String>,
}

/// One row: a server, its trust key and what it shows.
#[derive(Clone)]
pub(crate) struct McpRow {
    pub server: Server,
    pub key: String,
    pub status: Status,
}

/// A browser there is already (`088` US2.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub key: String,
    /// "Installed as “browser” · User".
    pub line: String,
}

/// A place Add server can save to (US3.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPlace {
    pub label: String,
    pub detail: String,
    pub level: Level,
    pub file: Option<PathBuf>,
    /// The names already saved there.
    pub taken: Vec<String>,
}

impl McpPlace {
    /// `entry`, new at this place.
    pub(crate) fn server(&self, entry: ServerEntry) -> Server {
        Server {
            entry,
            level: self.level.clone(),
            file: self.file.clone(),
            enabled: true,
            switch: (self.level.clone(), self.file.clone()),
            problem: None,
        }
    }
}

fn scope_of(level: &Level) -> Scope<'_> {
    match level {
        Level::User => Scope::User,
        Level::Workspace => Scope::Workspace,
        Level::Folder(root) => Scope::Project(root),
    }
}

fn read_only(file: Option<&Path>) -> bool {
    file.and_then(|f| std::fs::metadata(f).ok())
        .is_some_and(|m| m.permissions().readonly())
}

/// Label, color, detail and row action of a status (the table of US1).
fn look(status: &Status, server: &Server) -> (String, u32, String, Option<&'static str>) {
    let ago = |at: u64| {
        let secs = coris_agent::now_millis().saturating_sub(at) / 1000;
        format!("exited {} ago", crate::agent_sessions::duration_text(secs))
    };
    match status {
        Status::Off => (
            "Off".into(),
            theme::SUBTLE,
            "not passed to agents".into(),
            None,
        ),
        Status::Problem(p) => ("Failed to start".into(), theme::DANGER, p.clone(), None),
        Status::NotTrusted => (
            "Not trusted".into(),
            theme::WARNING,
            format!("from {} \u{b7} not started", server.level.label()),
            Some("Trust\u{2026}"),
        ),
        Status::NeedsValue => (
            "Needs a value".into(),
            theme::WARNING,
            "not supported yet".into(),
            None,
        ),
        Status::Unknown | Status::Probe(ProbeState::Starting) => (
            "Starting\u{2026}".into(),
            theme::PRIMARY,
            String::new(),
            None,
        ),
        Status::Probe(ProbeState::Running { tools, .. }) => {
            let off = tools
                .iter()
                .filter(|t| server.entry.tools_off.contains(&t.name))
                .count();
            (
                "Running".into(),
                theme::SUCCESS,
                format!("{} of {} tools", tools.len() - off, tools.len()),
                None,
            )
        }
        Status::Probe(ProbeState::NeedsSignIn) => {
            ("Needs sign-in".into(), theme::WARNING, "OAuth".into(), None)
        }
        Status::Probe(ProbeState::Failed { at, .. }) => (
            "Failed to start".into(),
            theme::DANGER,
            ago(*at),
            Some("Show output"),
        ),
    }
}

impl Shell {
    fn first_folder(&self) -> PathBuf {
        self.workspace
            .projects
            .iter()
            .find(|p| p.available)
            .map(|p| p.root.clone())
            .unwrap_or_else(|| std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from))
    }

    fn mcp_layer(&self, level: Level) -> Layer<'_> {
        let scope = scope_of(&level);
        let file = self.settings.file(scope).map(Path::to_path_buf);
        let servers = self.settings.layer_value(scope, KEY);
        Layer {
            level,
            file,
            servers,
        }
    }

    /// The servers that apply to `root`, merged over the three levels.
    pub(crate) fn mcp_servers_for(&self, root: &Path) -> Vec<Server> {
        mcp::merge(&[
            self.mcp_layer(Level::User),
            self.mcp_layer(Level::Workspace),
            self.mcp_layer(Level::Folder(root.to_path_buf())),
        ])
    }

    pub(crate) fn mcp_trusted(&self, server: &Server) -> bool {
        self.state
            .is_mcp_trusted(&trust_key(server))
            .unwrap_or(false)
    }

    /// Whether the user has `server` as the browser of agents (`088` FR-004).
    pub(crate) fn is_browser(&self, server: &Server) -> bool {
        self.state.is_browser(&trust_key(server)).unwrap_or(false)
    }

    /// The server Add server's Browser entry shows in place of adding a
    /// second one (`088` US2.3).
    fn installed_browser(&self, servers: impl IntoIterator<Item = Server>) -> Option<Installed> {
        let server = servers.into_iter().find(|s| self.is_browser(s))?;
        Some(Installed {
            key: trust_key(&server),
            line: format!(
                "Installed as \u{201c}{}\u{201d} \u{b7} {}",
                server.entry.name,
                server.level.label()
            ),
        })
    }

    /// The browser of any level, for Settings.
    pub(crate) fn browser_anywhere(&self) -> Option<Installed> {
        self.installed_browser(self.mcp_rows().into_iter().map(|r| r.server))
    }

    /// The browser of the sessions in `folder`.
    pub(crate) fn browser_in(&self, folder: &Path) -> Option<Installed> {
        self.installed_browser(self.mcp_servers_for(folder))
    }

    /// Settings › MCP servers with the server `key` selected.
    pub(crate) fn show_mcp_server(&mut self, key: String, cx: &mut Context<Self>) {
        self.settings_tab = true;
        self.settings_section = SettingsSection::McpServers;
        self.mcp_page.selected = Some(key);
        self.mcp_page.output = false;
        self.probe_unlisted_mcp(cx);
        self.select_center(crate::CenterTab::Settings, cx);
    }

    /// The page's rows: the User and Workspace servers, then each folder's
    /// own.
    pub(crate) fn mcp_rows(&self) -> Vec<McpRow> {
        let mut servers = mcp::merge(&[
            self.mcp_layer(Level::User),
            self.mcp_layer(Level::Workspace),
        ]);
        for project in self.workspace.projects.iter().filter(|p| p.available) {
            let level = Level::Folder(project.root.clone());
            servers.extend(
                self.mcp_servers_for(&project.root)
                    .into_iter()
                    .filter(|s| s.level == level),
            );
        }
        servers
            .into_iter()
            .map(|server| {
                let key = trust_key(&server);
                let status = mcp::status(
                    &server,
                    self.mcp_trusted(&server),
                    self.mcp.probes.get(&key),
                );
                McpRow {
                    server,
                    key,
                    status,
                }
            })
            .collect()
    }

    /// Hands every folder's sessions the servers they get, after a change
    /// to the settings, the folders or trust (`051` FR-007).
    pub(crate) fn refresh_mcp(&mut self, cx: &mut Context<Self>) {
        let (env, lookup) = {
            let agents = self.agents.read(cx);
            (agents.env().to_vec(), agents.command_lookup())
        };
        let first = self.first_folder();
        let launches: BTreeMap<PathBuf, mcp::McpLaunch> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| {
                let servers = self.mcp_servers_for(&p.root);
                let launch = mcp::launch(&servers, |s| self.mcp_trusted(s), &env, &lookup, &first);
                (p.root.clone(), launch)
            })
            .collect();
        let known: BTreeMap<PathBuf, Vec<crate::mcp_popover::KnownServer>> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| {
                let servers = self.mcp_servers_for(&p.root);
                let known = servers
                    .iter()
                    .map(crate::mcp_popover::KnownServer::of)
                    .collect();
                (p.root.clone(), known)
            })
            .collect();
        let browsers = known
            .keys()
            .filter_map(|root| Some((root.clone(), self.browser_in(root)?)))
            .collect();
        let places = self.mcp_places();
        self.agents.update(cx, |agents, _| {
            agents.mcp_browsers = browsers;
            agents.set_mcp_launches(launches);
            agents.set_mcp_known(known, places);
        });
        self.look_again_for_browsers(cx);
        // A changed entry is a new server to list (FR-006).
        if self.settings_tab && self.settings_section == SettingsSection::McpServers {
            self.probe_unlisted_mcp(cx);
        }
    }

    /// The servers New session will pass in `root`, with the folder's name
    /// for a folder's own (US5.4).
    pub(crate) fn mcp_chips(&self, root: &Path, cx: &App) -> Vec<(String, Option<String>)> {
        let Some(launch) = self.agents.read(cx).mcp_launch(root) else {
            return Vec::new();
        };
        let servers = self.mcp_servers_for(root);
        launch
            .servers
            .iter()
            .map(|l| {
                let folder = servers
                    .iter()
                    .find(|s| s.entry.name == l.name)
                    .and_then(|s| match &s.level {
                        Level::Folder(_) => Some(s.level.label()),
                        _ => None,
                    });
                (l.name.clone(), folder)
            })
            .collect()
    }

    /// Starts `server` by itself to list its tools (FR-006), unless it is
    /// off, broken, not trusted or already starting.
    pub(crate) fn probe_mcp(&mut self, server: Server, cx: &mut Context<Self>) {
        let key = trust_key(&server);
        let trusted = self.mcp_trusted(&server);
        if !matches!(mcp::status(&server, trusted, None), Status::Unknown)
            || !self.mcp.running.insert(key.clone())
        {
            return;
        }
        self.mcp.probes.insert(key.clone(), ProbeState::Starting);
        let (env, lookup) = {
            let agents = self.agents.read(cx);
            (agents.env().to_vec(), agents.command_lookup())
        };
        let cwd = server.level.cwd(&self.first_folder()).to_path_buf();
        let prober = self.mcp.prober.clone();
        let task = cx
            .background_executor()
            .spawn(async move { prober(&server, &cwd, &env, &lookup) });
        cx.spawn(async move |this, cx| {
            let ProbeResult { state, mut log } = task.await;
            this.update(cx, |this, cx| {
                this.mcp.running.remove(&key);
                let skip = log.len().saturating_sub(LOG_LINES);
                log.drain(..skip);
                this.mcp.probes.insert(key.clone(), state);
                this.mcp.logs.insert(key, log);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Lists the tools of every server that has no list yet: when the page
    /// opens (FR-006).
    pub(crate) fn probe_unlisted_mcp(&mut self, cx: &mut Context<Self>) {
        for row in self.mcp_rows() {
            if row.status == Status::Unknown {
                self.probe_mcp(row.server, cx);
            }
        }
    }

    /// Probes `key` again: Restart, Start after a failure.
    fn restart_mcp(&mut self, row: &McpRow, cx: &mut Context<Self>) {
        self.mcp.probes.remove(&row.key);
        self.probe_mcp(row.server.clone(), cx);
    }

    /// Writes the list of `level`'s file; a failure is shown.
    fn write_mcp(
        &mut self,
        level: &Level,
        list: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.settings.write(scope_of(level), KEY, list) {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save the setting: {error}")),
                window,
                cx,
            );
        }
        self.apply_settings_change(cx);
    }

    /// The switch, Stop and Start: `enabled` in the file whose value
    /// applies (US1.4).
    fn set_mcp_enabled(
        &mut self,
        row: &McpRow,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (level, _) = row.server.switch.clone();
        let list = self.settings.layer_value(scope_of(&level), KEY).cloned();
        let list = mcp::with_entry(list.as_ref(), &row.server.entry.name, |o| {
            o.insert("enabled".into(), Value::Bool(on));
        });
        self.write_mcp(&level, list, window, cx);
        if on {
            let name = row.server.entry.name.clone();
            if let Some(row) = self
                .mcp_rows()
                .into_iter()
                .find(|r| r.server.entry.name == name && r.server.level == row.server.level)
            {
                self.probe_mcp(row.server, cx);
            }
        }
    }

    /// A tool's tick: `tools_off` in the entry's own file (US2.3).
    fn toggle_mcp_tool(
        &mut self,
        row: &McpRow,
        tool: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let level = row.server.level.clone();
        let mut off = row.server.entry.tools_off.clone();
        match off.iter().position(|t| t == tool) {
            Some(i) => {
                off.remove(i);
            }
            None => off.push(tool.to_owned()),
        }
        let list = self.settings.layer_value(scope_of(&level), KEY).cloned();
        let list = mcp::with_entry(list.as_ref(), &row.server.entry.name, |o| {
            if off.is_empty() {
                o.remove("tools_off");
            } else {
                o.insert("tools_off".into(), serde_json::json!(off));
            }
        });
        self.write_mcp(&level, list, window, cx);
    }

    /// Trust… on a row: the dialog, then trust and start (US4).
    pub(crate) fn review_mcp(
        &mut self,
        server: &Server,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let config = shell.clone();
        let (server, file) = (server.clone(), server.file.clone());
        let browser = self.is_browser(&server);
        crate::dialog::trust_mcp(
            crate::dialog::TrustMcp {
                name: server.entry.name.clone().into(),
                target: server.entry.target().into(),
                remote: server.entry.url.is_some(),
                saved_to: self.mcp_file_label(&server.level, file.as_deref()).into(),
                caution: mcp::browser::caution(&server.entry, browser),
                on_trust: std::rc::Rc::new(move |_, cx| {
                    shell
                        .update(cx, |this, cx| this.trust_and_start(server.clone(), cx))
                        .ok();
                }),
                on_open_config: std::rc::Rc::new(move |window, cx| {
                    if let Some(file) = file.clone() {
                        config
                            .update(cx, |this, cx| this.open_file(file, window, cx))
                            .ok();
                    }
                }),
            },
            window,
            cx,
        );
    }

    /// The user said that `server` gives agents a browser (`088` FR-004).
    pub(crate) fn keep_as_browser(&mut self, server: &Server, cx: &mut Context<Self>) {
        if let Err(e) = self.state.mark_browser(&trust_key(server)) {
            self.error_toast(format!("Could not save the browser: {e}"), cx);
        }
    }

    fn trust_and_start(&mut self, server: Server, cx: &mut Context<Self>) {
        let key = trust_key(&server);
        if let Err(e) = self.state.trust_mcp(&key, coris_agent::now_millis() as i64) {
            self.error_toast(format!("Could not save the trusted server: {e}"), cx);
            return;
        }
        self.mcp_page.selected = Some(key);
        self.refresh_mcp(cx);
        self.probe_mcp(server, cx);
    }

    /// Uninstall: confirm, then the entry leaves its file (US2.8).
    fn uninstall_mcp(&mut self, row: &McpRow, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let (level, name, key) = (
            row.server.level.clone(),
            row.server.entry.name.clone(),
            row.key.clone(),
        );
        let file = self.mcp_file_label(&row.server.level, row.server.file.as_deref());
        crate::dialog::destructive(
            crate::dialog::Destructive {
                title: format!("Remove \u{201c}{name}\u{201d} from {file}?").into(),
                names: Vec::new(),
                consequence: "New sessions no longer get its tools.".into(),
                confirm: "Remove".into(),
                on_confirm: std::rc::Rc::new(move |window, cx| {
                    let (level, name, key) = (level.clone(), name.clone(), key.clone());
                    shell
                        .update(cx, |this, cx| {
                            let list = this.settings.layer_value(scope_of(&level), KEY).cloned();
                            let list = mcp::without_entry(list.as_ref(), &name);
                            let _ = this.state.forget_mcp(&key);
                            this.mcp_page.selected = None;
                            this.write_mcp(&level, list, window, cx);
                        })
                        .ok();
                }),
                typed: None,
            },
            window,
            cx,
        );
    }

    /// A file as the page writes it: `~` for home, "unsaved workspace".
    fn mcp_file_label(&self, level: &Level, file: Option<&Path>) -> String {
        match (level, file) {
            (_, Some(file)) => short_path(file),
            (Level::Workspace, None) => "unsaved workspace".into(),
            _ => level.label(),
        }
    }

    /// The places Add server offers (US3.5).
    pub(crate) fn mcp_places(&self) -> Vec<McpPlace> {
        let taken = |level: &Level| -> Vec<String> {
            self.settings
                .layer_value(scope_of(level), KEY)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|i| i.get("name").and_then(Value::as_str))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut places = Vec::new();
        if let Some(file) = self.settings.file(Scope::Workspace) {
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            places.push(McpPlace {
                label: "Workspace".into(),
                detail: format!("{name} \u{b7} everyone who opens it"),
                level: Level::Workspace,
                file: Some(file.to_path_buf()),
                taken: taken(&Level::Workspace),
            });
        }
        places.push(McpPlace {
            label: "User".into(),
            detail: "All your workspaces, on this computer".into(),
            level: Level::User,
            file: self.settings.file(Scope::User).map(Path::to_path_buf),
            taken: taken(&Level::User),
        });
        for project in self.workspace.projects.iter().filter(|p| p.available) {
            let level = Level::Folder(project.root.clone());
            let name = level.label();
            places.push(McpPlace {
                label: format!("Folder: {name}"),
                detail: format!("Only sessions in {name}"),
                file: Some(project.root.join(".coris").join("settings.json")),
                taken: taken(&level),
                level,
            });
        }
        places
    }

    /// Add server's last step: trust, then write, select and start (US3.6).
    pub(crate) fn add_mcp(
        &mut self,
        entry: ServerEntry,
        place: McpPlace,
        browser: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = place.server(entry.clone());
        let shell = cx.entity().downgrade();
        let config = shell.clone();
        let file = place.file.clone();
        let saved_to = self.mcp_file_label(&place.level, place.file.as_deref());
        crate::dialog::trust_mcp(
            crate::dialog::TrustMcp {
                name: entry.name.clone().into(),
                target: entry.target().into(),
                remote: entry.url.is_some(),
                saved_to: saved_to.clone().into(),
                caution: mcp::browser::caution(&entry, browser),
                on_trust: std::rc::Rc::new(move |window, cx| {
                    let (server, saved_to) = (server.clone(), saved_to.clone());
                    shell
                        .update(cx, |this, cx| {
                            this.mcp_page.saved = Some(format!(
                                "Saved to {saved_to} \u{b7} applies to new sessions"
                            ));
                            this.settings_tab = true;
                            this.settings_section = SettingsSection::McpServers;
                            this.select_center(crate::CenterTab::Settings, cx);
                            this.save_trusted_mcp(server, browser, window, cx);
                        })
                        .ok();
                }),
                on_open_config: std::rc::Rc::new(move |window, cx| {
                    if let Some(file) = file.clone().filter(|f| f.is_file()) {
                        config
                            .update(cx, |this, cx| this.open_file(file, window, cx))
                            .ok();
                    }
                }),
            },
            window,
            cx,
        );
    }

    /// Writes a new server to the file of its level and trusts it, on the
    /// user's consent (`051` US3.6, `052` US1b); one added as a browser is
    /// kept as one (`088` FR-004).
    pub(crate) fn save_trusted_mcp(
        &mut self,
        server: Server,
        browser: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let level = server.level.clone();
        let list = self.settings.layer_value(scope_of(&level), KEY).cloned();
        let list = mcp::with_added(list.as_ref(), &server.entry);
        self.write_mcp(&level, list, window, cx);
        // As the page reads it back: the trust key holds the file the
        // settings store names.
        let written = self
            .mcp_rows()
            .into_iter()
            .find(|r| r.server.level == level && r.server.entry.name == server.entry.name);
        let server = written.map_or(server, |r| r.server);
        if browser {
            self.keep_as_browser(&server, cx);
        }
        self.trust_and_start(server, cx);
    }

    /// The page (US1, US2, US6).
    pub(crate) fn mcp_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.mcp_rows();
        let selected = self
            .mcp_page
            .selected
            .as_ref()
            .and_then(|k| rows.iter().position(|r| &r.key == k))
            .or((!rows.is_empty()).then_some(0));
        let mono = Fonts::mono(cx);
        let errors: Vec<String> = self
            .settings
            .errors()
            .into_iter()
            .map(|e| format!("Could not read {}: {}", short_path(&e.path), e.message))
            .collect();

        let mut list = div()
            .id("mcp-list")
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::PANEL))
            .overflow_hidden();
        for (i, row) in rows.iter().enumerate() {
            list = list.child(self.mcp_row_element(i, row, selected == Some(i), &mono, cx));
        }
        list = list.child(
            div()
                .id("mcp-add-row")
                .h(size(theme::MCP_ADD_ROW_HEIGHT))
                .px(size(theme::SPACE_14))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .text_size(theme::text(theme::TEXT_MCP_ADD))
                .text_color(color(theme::MUTED))
                .hover(|s| s.bg(color(theme::ELEVATED)))
                .child(codicon(Codicon::Add, theme::ICON_SIZE_SMALL, theme::MUTED))
                .child("Add server\u{2026}")
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .child("MCP: Add Server"),
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_add_mcp(window, cx)),
                )
                .test_support(),
        );

        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_CAPTION_GAP))
            .child(caption("INSTALLED"))
            .child(list.test_support())
            .children(self.mcp_page.saved.clone().map(|saved| {
                div()
                    .id("mcp-saved")
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(saved.clone())
                    .aria_label(saved)
                    .test_support()
            }));

        let detail = selected.map(|i| self.mcp_detail(&rows[i], &mono, cx));
        div()
            .id("mcp-page")
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::SPACE_16))
                    .child(div().flex_1().min_w_0().child(crate::settings_view::section_head(
                        "MCP servers",
                        "Tools and data that Coris hands to each agent when a session starts. \
                         Changes apply to new sessions.",
                    )))
                    .child(
                        div()
                            .id("mcp-add")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_12))
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(size(theme::SPACE_6))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::BORDER_STRONG))
                            .bg(color(theme::ELEVATED))
                            .cursor_pointer()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::PRIMARY))
                            .child(codicon(Codicon::Add, theme::ICON_SIZE_SMALL, theme::PRIMARY))
                            .child("Add server")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_add_mcp(window, cx)
                            }))
                            .test_support(),
                    ),
            )
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("Servers from every level are merged; a folder can turn one off."),
            )
            .children(errors.into_iter().enumerate().map(|(i, e)| {
                div()
                    .id(SharedString::from(format!("mcp-file-error-{i}")))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(e.clone())
                    .aria_label(e)
                    .test_support()
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::GENERAL_GAP))
                    .child(left)
                    .children(detail),
            )
            .test_support()
            .into_any_element()
    }

    fn mcp_row_element(
        &self,
        i: usize,
        row: &McpRow,
        selected: bool,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, tint, detail, action) = look(&row.status, &row.server);
        let on = row.server.enabled;
        let locked = read_only(row.server.switch.1.as_deref());
        let id = |part: &str| SharedString::from(format!("mcp-{part}-{i}"));
        let key = row.key.clone();
        let (r1, r2, r3) = (row.clone(), row.clone(), row.clone());
        div()
            .id(id("row"))
            .relative()
            .h(theme::room_for_two(theme::MCP_ROW_HEIGHT))
            .pl(size(theme::SPACE_14))
            .pr(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .border_b_1()
            .border_color(color(theme::BORDER))
            .cursor_pointer()
            .when(selected, |r| r.bg(color(theme::ELEVATED)))
            .when(selected, |r| {
                r.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(size(theme::SPACE_2))
                        .bg(color(theme::PRIMARY)),
                )
            })
            .child(crate::widgets::dot(tint, theme::MCP_DOT))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_2))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .id(id("name"))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(row.server.entry.name.clone())
                                    .test_support(),
                            )
                            .child(
                                chip()
                                    .id(id("level"))
                                    .text_size(theme::text(theme::TEXT_XS))
                                    .child(row.server.level.label())
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child(row.server.entry.transport_label()),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_MCP_MONO))
                            .text_color(color(theme::MUTED))
                            .child(row.server.entry.target()),
                    ),
            )
            .child(
                div()
                    .w(size(theme::MCP_STATUS_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(id("status"))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(tint))
                            .child(label.clone())
                            .aria_label(label)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id(id("detail"))
                            .truncate()
                            .text_size(theme::text(theme::TEXT_MCP_MONO))
                            .text_color(color(theme::MUTED))
                            .child(detail.clone())
                            .aria_label(detail)
                            .test_support(),
                    ),
            )
            .children(action.map(|action| {
                chip()
                    .id(id("action"))
                    .h(theme::room(theme::MCP_ACTION_HEIGHT, theme::TEXT_BASE))
                    .cursor_pointer()
                    .text_color(color(if action == "Trust\u{2026}" {
                        theme::WARNING
                    } else {
                        theme::FOREGROUND_BRIGHT
                    }))
                    .child(action)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.mcp_page.selected = Some(r1.key.clone());
                        if action == "Show output" {
                            this.mcp_page.output = true;
                            cx.notify();
                        } else {
                            this.review_mcp(&r1.server, window, cx);
                        }
                    }))
                    .test_support()
            }))
            .child(
                div()
                    .id(id("switch"))
                    .w(size(theme::GENERAL_SWITCH_WIDTH))
                    .h(size(theme::GENERAL_SWITCH_HEIGHT))
                    .flex_shrink_0()
                    .rounded(size(theme::GENERAL_SWITCH_HEIGHT / 2.))
                    .px(size(theme::SPACE_2))
                    .flex()
                    .items_center()
                    .bg(color(if on {
                        theme::SUCCESS
                    } else {
                        theme::BORDER_STRONG
                    }))
                    .when(on, |s| s.justify_end())
                    .child(
                        div()
                            .size(size(theme::GENERAL_SWITCH_KNOB))
                            .rounded_full()
                            .bg(color(theme::FOREGROUND_BRIGHT)),
                    )
                    .aria_label(if on { "On" } else { "Off" })
                    .when(locked, |s| {
                        s.opacity(theme::DISABLED_OPACITY)
                            .tooltip(|window, cx| Tooltip::new("Read-only file").build(window, cx))
                    })
                    .when(!locked && row.server.problem.is_none(), |s| {
                        s.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.set_mcp_enabled(&r2, !on, window, cx)
                            },
                        ))
                    })
                    .test_support(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if this.mcp_page.selected.as_ref() != Some(&key) {
                    this.mcp_page.output = false;
                }
                this.mcp_page.selected = Some(r3.key.clone());
                cx.notify();
            }))
            .test_support()
            .into_any_element()
    }

    fn mcp_detail(&self, row: &McpRow, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let (label, tint, _, _) = look(&row.status, &row.server);
        let entry = &row.server.entry;
        let locked = read_only(row.server.file.as_deref());
        let main = match &row.status {
            Status::Probe(ProbeState::Running { .. } | ProbeState::Starting) | Status::Unknown => {
                Some("Stop")
            }
            Status::Off | Status::Probe(ProbeState::Failed { .. }) => Some("Start"),
            Status::NotTrusted => Some("Trust\u{2026}"),
            _ => None,
        };
        let button = |id: &'static str| {
            div()
                .id(id)
                .h(size(theme::MCP_BUTTON_HEIGHT))
                .px(size(theme::SPACE_10))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .rounded(size(theme::RADIUS_BUTTON))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .cursor_pointer()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        };
        let (r_main, r_restart, r_del) = (row.clone(), row.clone(), row.clone());
        let file = row.server.file.clone();
        let mut buttons = div().flex().flex_wrap().gap(size(theme::SPACE_6));
        if let Some(main) = main {
            buttons = buttons.child(
                button("mcp-main")
                    .child(main)
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, window, cx| match main {
                            "Stop" => this.set_mcp_enabled(&r_main, false, window, cx),
                            "Trust\u{2026}" => this.review_mcp(&r_main.server, window, cx),
                            _ if r_main.status == Status::Off => {
                                this.set_mcp_enabled(&r_main, true, window, cx)
                            }
                            _ => this.restart_mcp(&r_main, cx),
                        }),
                    )
                    .test_support(),
            );
        }
        buttons = buttons
            .child(
                button("mcp-restart")
                    .child(codicon(
                        Codicon::DebugRestart,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .child("Restart")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.restart_mcp(&r_restart, cx)
                    }))
                    .test_support(),
            )
            .child(
                button("mcp-output")
                    .child(codicon(
                        Codicon::Terminal,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .child("Output")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.mcp_page.output = !this.mcp_page.output;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .child(
                button("mcp-edit-config")
                    .child("Edit config")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if let Some(file) = file.clone().filter(|f| f.is_file()) {
                            this.open_file(file, window, cx);
                        }
                    }))
                    .test_support(),
            )
            .when(!locked, |b| {
                b.child(
                    button("mcp-uninstall")
                        .text_color(color(theme::DANGER))
                        .child("Uninstall")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.uninstall_mcp(&r_del, window, cx)
                        }))
                        .test_support(),
                )
            });

        let error = match &row.status {
            Status::Problem(p) => Some(p.clone()),
            Status::Probe(ProbeState::Failed { reason, .. }) => Some(reason.clone()),
            _ => None,
        };
        let log = self.mcp.logs.get(&row.key).cloned().unwrap_or_default();
        let output = self.mcp_page.output.then(|| {
            div()
                .id("mcp-log")
                .h(size(theme::MCP_LOG_HEIGHT))
                .overflow_y_scroll()
                .px(size(theme::SPACE_10))
                .py(size(theme::SPACE_6))
                .rounded(size(theme::RADIUS_BUTTON))
                .bg(color(theme::SUNKEN))
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_MCP_MONO))
                .text_color(color(theme::MUTED))
                .aria_label(log.join("\n"))
                .when(log.is_empty(), |d| d.child("No output yet."))
                .children(log.iter().map(|l| div().child(l.clone())))
                .test_support()
        });

        let tools = match &row.status {
            Status::Probe(ProbeState::Running { tools, .. }) => Some(tools.clone()),
            _ => None,
        };
        let empty = match &row.status {
            Status::Probe(ProbeState::NeedsSignIn) => {
                Some("Start a session to sign in: the agent asks for it when the session starts.")
            }
            Status::Probe(ProbeState::Failed { .. }) | Status::Problem(_) => {
                Some("No tools: the server did not start. Output has the full log.")
            }
            Status::Off => {
                Some("Off: not passed to agents. Turn it on to start it and list its tools.")
            }
            Status::Unknown | Status::Probe(ProbeState::Starting) => {
                Some("Starting\u{2026} its tools appear once it answers.")
            }
            Status::NotTrusted => Some("Not started: trust it to start it and list its tools."),
            Status::NeedsValue => Some(
                "Not started: it needs a value Coris cannot keep yet (an ${input:\u{2026}} \
                 reference).",
            ),
            Status::Probe(ProbeState::Running { .. }) => None,
        };
        let tools_head = tools.as_ref().map(|tools| {
            let off = tools
                .iter()
                .filter(|t| entry.tools_off.contains(&t.name))
                .count();
            format!("{} of {} on", tools.len() - off, tools.len())
        });
        let tool_rows = tools
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(n, tool)| {
                let ticked = !entry.tools_off.contains(&tool.name);
                let row = row.clone();
                let name = tool.name.clone();
                div()
                    .id(SharedString::from(format!("mcp-tool-{n}")))
                    .h(size(theme::MCP_TOOL_ROW_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .when(!locked, |r| r.cursor_pointer())
                    .child(
                        div()
                            .size(size(theme::MCP_TICK))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::SPACE_2))
                            .border_1()
                            .border_color(color(if ticked {
                                theme::PRIMARY
                            } else {
                                theme::MCP_TICK_OFF
                            }))
                            .when(ticked, |b| {
                                b.bg(color(theme::PRIMARY)).child(codicon(
                                    Codicon::Check,
                                    theme::MCP_TICK - 4.,
                                    theme::PANEL,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .w(size(theme::MCP_TOOL_NAME_WIDTH))
                            .flex_shrink_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(if ticked {
                                theme::FOREGROUND_BRIGHT
                            } else {
                                theme::SUBTLE
                            }))
                            .when(!ticked, |d| d.line_through())
                            .child(tool.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(tool.description.clone()),
                    )
                    .aria_label(if ticked {
                        format!("{} on", tool.name)
                    } else {
                        format!("{} off", tool.name)
                    })
                    .when(!locked, |r| {
                        r.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.toggle_mcp_tool(&row, &name, window, cx)
                        }))
                    })
                    .test_support()
            });

        let agents = self.mcp_agents_line(row, cx);
        let file = self.mcp_file_label(&row.server.level, row.server.file.as_deref());
        let raw = self
            .settings
            .layer_value(scope_of(&row.server.level), KEY)
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .find(|i| i.get("name").and_then(Value::as_str) == Some(entry.name.as_str()))
                    .cloned()
            })
            .unwrap_or_else(|| serde_json::to_value(entry).unwrap_or(Value::Null));
        let saved = format!(
            "// {file}\n{}",
            serde_json::to_string_pretty(&raw).unwrap_or_default()
        );

        div()
            .id("mcp-detail")
            .w(size(theme::MCP_DETAIL_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_14))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_8))
                    .py(size(theme::SPACE_12))
                    .px(size(theme::SPACE_14))
                    .rounded(size(theme::RADIUS_CARD))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::PANEL))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .id("mcp-detail-name")
                                    .text_size(theme::text(theme::TEXT_MCP_NAME))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(entry.name.clone())
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .id("mcp-detail-status")
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(tint))
                                    .child(label.clone())
                                    .aria_label(label)
                                    .test_support(),
                            ),
                    )
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_MCP_MONO))
                            .text_color(color(theme::MUTED))
                            .child(format!(
                                "{} \u{b7} {}",
                                entry.transport_label(),
                                entry.target()
                            )),
                    )
                    .child(buttons)
                    .children(output)
                    .children(error.map(|e| {
                        div()
                            .id("mcp-error")
                            .px(size(theme::SPACE_10))
                            .py(size(theme::SPACE_6))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::MCP_ERROR_BACKGROUND))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::DANGER))
                            .child(e.clone())
                            .aria_label(e)
                            .test_support()
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::GENERAL_CAPTION_GAP))
                    .child(caption("TOOLS").children(tools_head.map(|h| {
                        div()
                            .id("mcp-tools-count")
                            .font_weight(FontWeight::MEDIUM)
                            .child(h.clone())
                            .aria_label(h)
                            .test_support()
                    })))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .py(size(theme::SPACE_4))
                            .rounded(size(theme::RADIUS_CARD))
                            .border_1()
                            .border_color(color(theme::BORDER_STRONG))
                            .bg(color(theme::PANEL))
                            .children(tool_rows)
                            .children(empty.map(|e| {
                                div()
                                    .id("mcp-tools-empty")
                                    .px(size(theme::SPACE_12))
                                    .py(size(theme::SPACE_10))
                                    .text_size(theme::text(theme::TEXT_SM))
                                    .text_color(color(theme::MUTED))
                                    .child(e)
                                    .aria_label(e)
                                    .test_support()
                            })),
                    )
                    .child(
                        div()
                            .id("mcp-agents")
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(agents.clone())
                            .aria_label(agents)
                            .test_support(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::GENERAL_CAPTION_GAP))
                    .child(caption("SAVED AS"))
                    .child(
                        div()
                            .id("mcp-saved-as")
                            .px(size(theme::SPACE_12))
                            .py(size(theme::SPACE_8))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::SUNKEN))
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .children(saved.lines().map(|l| div().child(l.to_owned())))
                            .aria_label(saved.clone())
                            .test_support(),
                    ),
            )
            .test_support()
            .into_any_element()
    }

    /// Which agents get the server, and which see its unticked tools
    /// (US2.5).
    fn mcp_agents_line(&self, row: &McpRow, cx: &App) -> String {
        let agents = self.agents.read(cx);
        let names: Vec<String> = agents
            .registry()
            .entries()
            .iter()
            .filter(|e| e.is_found())
            .map(|e| e.definition.name.clone())
            .collect();
        if !row.server.entry.tools_off.is_empty() {
            return "Unticked tools: Claude Code never sees them. Other agents still see them, \
                    and Coris refuses their calls without asking, like a Deny rule."
                .into();
        }
        if row.server.entry.url.is_none() {
            return format!("Passed to {} when on.", list(&names));
        }
        let (http, sse) = agents.mcp_remote_agents();
        let takers = if row.server.entry.transport == Some(mcp::Transport::Sse) {
            sse
        } else {
            http
        };
        let others: Vec<String> = names
            .iter()
            .filter(|n| !takers.contains(n))
            .cloned()
            .collect();
        let kind = row.server.entry.transport_label();
        // Known without a session: Codex takes no SSE server, and version 2
        // of the protocol, which Claude Code speaks, has none (`073`).
        let refuse: Vec<String> = agents
            .registry()
            .entries()
            .iter()
            .filter(|e| e.is_found() && e.definition.install.is_some())
            .map(|e| e.definition.name.clone())
            .collect();
        if row.server.entry.transport == Some(mcp::Transport::Sse)
            && takers.is_empty()
            && let Some(line) = no_sse(&refuse)
        {
            return line;
        }
        match (takers.is_empty(), others.is_empty()) {
            (true, _) => format!(
                "Passed to agents that accept {kind} servers; none has said so in a session yet."
            ),
            (false, true) => format!("Passed to {}.", list(&takers)),
            (false, false) => format!(
                "Passed to agents that accept {kind} servers: {}. {} {} not say so, so \
                 their sessions start without it.",
                list(&takers),
                list(&others),
                if others.len() == 1 { "does" } else { "do" }
            ),
        }
    }
}

fn list(names: &[String]) -> String {
    match names {
        [] => "no agent found".to_owned(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The agents that do not accept a server of type SSE, if any.
fn no_sse(agents: &[String]) -> Option<String> {
    let verb = if agents.len() == 1 { "does" } else { "do" };
    (!agents.is_empty()).then(|| {
        format!(
            "{} {verb} not accept SSE servers: sessions start without it.",
            list(agents)
        )
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use coris_agent::mcp::Tool;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;
    use serde_json::json;

    use super::*;
    use crate::files::tests::Opened;
    use crate::general_view::tests::open_two;
    use crate::git_panel::tests::{click, label, present, with};

    /// Every probe answers with two tools, or with `failed`; the names of
    /// the servers probed are kept.
    pub(crate) fn fake(
        o: &Opened,
        cx: &mut TestAppContext,
        failed: bool,
    ) -> Arc<Mutex<Vec<String>>> {
        let probed = Arc::new(Mutex::new(Vec::new()));
        let seen = probed.clone();
        o.shell.update(cx, |shell, _| {
            shell.mcp.prober = Arc::new(move |server: &Server, _: &Path, _: &[_], _: &_| {
                seen.lock().unwrap().push(server.entry.name.clone());
                let tool = |name: &str| Tool {
                    name: name.into(),
                    description: format!("{name} does it"),
                };
                if failed {
                    ProbeResult {
                        state: ProbeState::Failed {
                            reason: "exited with status 1".into(),
                            at: coris_agent::now_millis(),
                        },
                        log: vec!["starting".into(), "boom".into()],
                    }
                } else {
                    ProbeResult {
                        state: ProbeState::Running {
                            tools: vec![tool("read_file"), tool("write_file")],
                            at: coris_agent::now_millis(),
                        },
                        log: vec!["ready".into()],
                    }
                }
            });
        });
        probed
    }

    fn open_page(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-mcp servers");
        assert!(present(cx, o.window, "mcp-page"));
    }

    fn user_file(o: &Opened) -> PathBuf {
        o.dir.path().join("user").join("settings.json")
    }

    fn proj(o: &Opened) -> PathBuf {
        std::fs::canonicalize(o.dir.path().join("proj")).unwrap()
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn user_with(server: serde_json::Value) -> String {
        json!({ "mcp": { "servers": [server] } }).to_string()
    }

    fn sh(name: &str) -> serde_json::Value {
        json!({ "name": name, "command": "/bin/sh", "args": ["-c", "true"] })
    }

    fn trust_first(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "mcp-action-0");
        assert!(present(cx, o.window, "dialog-mcp-target"));
        click(cx, o.window, "dialog-confirm");
    }

    #[gpui_kit::test]
    fn the_nav_lists_mcp_servers_after_agents_and_an_empty_page_offers_add(
        cx: &mut TestAppContext,
    ) {
        // As `Settings.dc.html`: MCP servers, Language servers, Permissions.
        assert_eq!(SettingsSection::ALL[1], SettingsSection::Agents);
        assert_eq!(SettingsSection::ALL[2], SettingsSection::McpServers);
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert_eq!(
            label(cx, o.window, "settings-nav-mcp servers"),
            "MCP servers (current)"
        );
        assert!(!present(cx, o.window, "mcp-row-0"));
        assert!(!present(cx, o.window, "mcp-detail"));
        assert!(present(cx, o.window, "mcp-add-row"));
    }

    #[gpui_kit::test]
    fn a_trusted_server_runs_and_the_switch_writes_enabled(cx: &mut TestAppContext) {
        let o = open_two(cx, &user_with(sh("files")), json!({}), "");
        let probed = fake(&o, cx, false);
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Not trusted");
        assert_eq!(
            label(cx, o.window, "mcp-detail-0"),
            "from User \u{b7} not started"
        );
        assert!(probed.lock().unwrap().is_empty(), "never probes untrusted");

        trust_first(cx, &o);
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Running");
        assert_eq!(label(cx, o.window, "mcp-detail-0"), "2 of 2 tools");
        assert_eq!(*probed.lock().unwrap(), vec!["files".to_owned()]);

        click(cx, o.window, "mcp-switch-0");
        assert!(read(&user_file(&o)).contains("\"enabled\": false"));
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Off");
        assert_eq!(label(cx, o.window, "mcp-switch-0"), "Off");
        click(cx, o.window, "mcp-switch-0");
        assert!(read(&user_file(&o)).contains("\"enabled\": true"));
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Running");
    }

    #[gpui_kit::test]
    fn a_folder_server_waits_for_trust_and_a_changed_command_asks_again(cx: &mut TestAppContext) {
        let proj_json = user_with(sh("repo-tools"));
        let o = open_two(cx, "", json!({}), &proj_json);
        let probed = fake(&o, cx, false);
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Not trusted");
        assert!(probed.lock().unwrap().is_empty());
        let launched = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .agents
                .read(cx)
                .mcp_launch(&proj(&o))
                .map(|l| l.servers.len())
        });
        assert_eq!(launched, Some(0), "no session gets an untrusted server");

        // Trust… in the detail card.
        assert_eq!(label(cx, o.window, "mcp-detail-status"), "Not trusted");
        click(cx, o.window, "mcp-main");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Running");
        let launched = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .agents
                .read(cx)
                .mcp_launch(&proj(&o))
                .map(|l| l.servers.len())
        });
        assert_eq!(launched, Some(1));
        // Trust is kept in the state, never in a settings file.
        assert!(!read(&user_file(&o)).contains("trust"));
        assert!(!read(&proj(&o).join(".coris/settings.json")).contains("trust"));

        // Another argument: trusted no more.
        let root = proj(&o);
        o.shell.update(cx, |shell, cx| {
            let changed =
                json!([{ "name": "repo-tools", "command": "/bin/sh", "args": ["-c", "exit 0"] }]);
            shell
                .settings
                .write(Scope::Project(&root), KEY, changed)
                .unwrap();
            shell.apply_settings_change(cx);
        });
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Not trusted");
        assert_eq!(probed.lock().unwrap().len(), 1);
    }

    #[gpui_kit::test]
    fn the_detail_card_ticks_tools_and_uninstalls(cx: &mut TestAppContext) {
        let o = open_two(cx, &user_with(sh("files")), json!({}), "");
        fake(&o, cx, false);
        open_page(cx, &o);
        trust_first(cx, &o);
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-detail-status"), "Running");
        assert_eq!(label(cx, o.window, "mcp-tools-count"), "2 of 2 on");
        assert_eq!(label(cx, o.window, "mcp-tool-0"), "read_file on");
        assert!(present(cx, o.window, "mcp-restart"));
        assert!(present(cx, o.window, "mcp-edit-config"));
        assert_eq!(
            label(cx, o.window, "mcp-agents"),
            "Passed to no agent found when on.".replace("no agent found", &agents_list(cx, &o))
        );
        let saved = label(cx, o.window, "mcp-saved-as");
        assert!(saved.starts_with("// "), "{saved}");
        assert!(saved.contains("settings.json"), "{saved}");
        assert!(saved.contains("\"name\": \"files\""), "{saved}");

        click(cx, o.window, "mcp-tool-1");
        assert!(read(&user_file(&o)).contains("\"tools_off\""));
        assert!(read(&user_file(&o)).contains("write_file"));
        assert_eq!(label(cx, o.window, "mcp-tools-count"), "1 of 2 on");
        assert_eq!(label(cx, o.window, "mcp-tool-1"), "write_file off");
        assert_eq!(label(cx, o.window, "mcp-detail-0"), "1 of 2 tools");
        assert!(label(cx, o.window, "mcp-agents").starts_with("Unticked tools"));
        click(cx, o.window, "mcp-tool-1");
        assert!(!read(&user_file(&o)).contains("tools_off"));

        click(cx, o.window, "mcp-uninstall");
        click(cx, o.window, "dialog-confirm");
        assert!(!read(&user_file(&o)).contains("files"));
        assert!(!present(cx, o.window, "mcp-row-0"));
        assert!(!present(cx, o.window, "mcp-detail"));
    }

    /// The agents line lists the agents found, as the page does.
    #[test]
    fn an_sse_server_names_the_agents_that_do_not_accept_it() {
        assert_eq!(super::no_sse(&[]), None);
        assert_eq!(
            super::no_sse(&["Claude Code".into(), "Codex".into()]).unwrap(),
            "Claude Code and Codex do not accept SSE servers: sessions start without it."
        );
        assert!(
            super::no_sse(&["Claude Code".into()])
                .unwrap()
                .starts_with("Claude Code does not")
        );
    }

    fn agents_list(cx: &mut TestAppContext, o: &Opened) -> String {
        cx.update(|cx| {
            let names: Vec<String> = o
                .shell
                .read(cx)
                .agents
                .read(cx)
                .registry()
                .entries()
                .iter()
                .filter(|e| e.is_found())
                .map(|e| e.definition.name.clone())
                .collect();
            match names.as_slice() {
                [] => "no agent found".to_owned(),
                [one] => one.clone(),
                [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
            }
        })
    }

    #[gpui_kit::test]
    fn a_failed_server_shows_its_error_and_output(cx: &mut TestAppContext) {
        let o = open_two(cx, &user_with(sh("broken")), json!({}), "");
        fake(&o, cx, true);
        open_page(cx, &o);
        trust_first(cx, &o);
        cx.run_until_parked();
        assert_eq!(label(cx, o.window, "mcp-status-0"), "Failed to start");
        assert!(label(cx, o.window, "mcp-detail-0").ends_with(" ago"));
        assert_eq!(label(cx, o.window, "mcp-error"), "exited with status 1");
        assert!(label(cx, o.window, "mcp-tools-empty").starts_with("No tools"));
        assert!(!present(cx, o.window, "mcp-log"));

        click(cx, o.window, "mcp-action-0");
        assert_eq!(label(cx, o.window, "mcp-log"), "starting\nboom");
        click(cx, o.window, "mcp-output");
        assert!(!present(cx, o.window, "mcp-log"));
        click(cx, o.window, "mcp-output");
        assert!(present(cx, o.window, "mcp-log"));
    }

    #[gpui_kit::test]
    fn a_broken_file_is_named_and_a_read_only_file_is_not_written(cx: &mut TestAppContext) {
        let o = open_two(cx, &user_with(sh("files")), json!({}), "{ not json");
        fake(&o, cx, false);
        open_page(cx, &o);
        assert!(label(cx, o.window, "mcp-file-error-0").starts_with("Could not read"));

        let file = user_file(&o);
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();
        let before = read(&file);
        click(cx, o.window, "mcp-switch-0");
        assert_eq!(read(&file), before);
        assert!(!present(cx, o.window, "mcp-uninstall"));
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(&file, perms).unwrap();
    }

    fn type_add(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let palette = cx.update(|cx| o.shell.read(cx).palette.clone().unwrap());
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            let query = palette.read(cx).query.clone();
            query.update(cx, |q, cx| q.set_value(text, w, cx));
        });
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn add_server_takes_four_steps_then_trusts_writes_and_starts(cx: &mut TestAppContext) {
        let o = open_two(cx, &user_with(sh("files-mcp")), json!({}), "");
        let probed = fake(&o, cx, false);
        open_page(cx, &o);
        click(cx, o.window, "mcp-add");
        assert_eq!(
            label(cx, o.window, "mcp-add-title"),
            "Choose the type of MCP server to add"
        );
        assert_eq!(label(cx, o.window, "mcp-add-step"), "Step 1 of 4");
        assert_eq!(label(cx, o.window, "mcp-add-choice-0"), "Browser");
        assert_eq!(label(cx, o.window, "mcp-add-choice-1"), "Command (stdio)");
        type_add(cx, &o, "npm");
        assert!(!present(cx, o.window, "mcp-add-choice-1"));
        assert_eq!(label(cx, o.window, "mcp-add-choice-3"), "npm package");
        press(cx, &o, "enter");

        assert_eq!(
            label(cx, o.window, "mcp-add-title"),
            "Enter the npm package"
        );
        assert_eq!(label(cx, o.window, "mcp-add-step"), "Step 2 of 4");
        assert_eq!(
            label(cx, o.window, "mcp-add-hint"),
            "Runs on your computer. You trust it before its first start."
        );
        press(cx, &o, "enter");
        assert_eq!(label(cx, o.window, "mcp-add-step"), "Step 2 of 4");
        assert_eq!(label(cx, o.window, "mcp-add-error"), "Enter a package.");
        type_add(cx, &o, "@acme/files-mcp@1.2");
        assert!(!present(cx, o.window, "mcp-add-error"));
        click(cx, o.window, "mcp-add-continue");

        assert_eq!(label(cx, o.window, "mcp-add-step"), "Step 3 of 4");
        let palette = cx.update(|cx| o.shell.read(cx).palette.clone().unwrap());
        assert_eq!(
            cx.update(|cx| palette.read(cx).query.read(cx).value().to_string()),
            "files-mcp"
        );
        type_add(cx, &o, "bad name");
        press(cx, &o, "enter");
        assert_eq!(
            label(cx, o.window, "mcp-add-error"),
            coris_agent::mcp::NAME_RULE
        );
        type_add(cx, &o, "files-mcp");
        press(cx, &o, "enter");

        assert_eq!(label(cx, o.window, "mcp-add-step"), "Step 4 of 4");
        assert_eq!(
            label(cx, o.window, "mcp-add-title"),
            "Where should Coris save \u{201c}files-mcp\u{201d}?"
        );
        assert_eq!(label(cx, o.window, "mcp-add-choice-0"), "Workspace");
        assert_eq!(label(cx, o.window, "mcp-add-choice-1"), "User");
        assert_eq!(label(cx, o.window, "mcp-add-choice-2"), "Folder: proj");
        // The user file has a "files-mcp" already.
        click(cx, o.window, "mcp-add-choice-1");
        assert!(label(cx, o.window, "mcp-add-error").contains("already saved there"));
        click(cx, o.window, "mcp-add-choice-2");
        assert!(cx.update(|cx| o.shell.read(cx).palette.is_none()));
        assert!(label(cx, o.window, "dialog-mcp-target").contains("npx -y @acme/files-mcp@1.2"));
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();

        let written = read(&proj(&o).join(".coris/settings.json"));
        assert!(written.contains("\"npx\""), "{written}");
        assert!(written.contains("@acme/files-mcp@1.2"), "{written}");
        assert!(label(cx, o.window, "mcp-saved").starts_with("Saved to "));
        assert_eq!(label(cx, o.window, "mcp-detail-status"), "Running");
        assert_eq!(probed.lock().unwrap().as_slice(), ["files-mcp"]);
    }

    /// `088` US2.2 to 2.5, in Settings.
    #[gpui_kit::test]
    fn the_browser_entry_is_filled_in_trusted_with_care_and_added_once(cx: &mut TestAppContext) {
        let o = open_two(cx, "{}", json!({}), "");
        fake(&o, cx, false);
        open_page(cx, &o);
        let steps = |cx: &mut TestAppContext, command: &str| {
            click(cx, o.window, "mcp-add");
            assert_eq!(label(cx, o.window, "mcp-add-choice-0"), "Browser");
            click(cx, o.window, "mcp-add-choice-0");
            let palette = cx.update(|cx| o.shell.read(cx).palette.clone().unwrap());
            let typed = |cx: &mut TestAppContext| {
                cx.update(|cx| palette.read(cx).query.read(cx).value().to_string())
            };
            assert_eq!(typed(cx), mcp::browser::COMMAND);
            assert!(label(cx, o.window, "mcp-add-hint").starts_with("Opens its own window"));
            type_add(cx, &o, command);
            press(cx, &o, "enter");
            assert_eq!(typed(cx), mcp::browser::NAME);
            press(cx, &o, "enter");
            click(cx, o.window, "mcp-add-choice-1");
        };
        steps(cx, "/bin/sh --extension");
        assert!(label(cx, o.window, "dialog-mcp-caution").contains("the browser you use yourself"));
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "dialog-mcp-target"));
        assert_eq!(read(&user_file(&o)), "{}");
        assert!(o.shell.update(cx, |s, _| s.browser_anywhere().is_none()));

        steps(cx, "/bin/sh --isolated");
        assert_eq!(
            label(cx, o.window, "dialog-mcp-caution"),
            "The browser should not be signed in to your real accounts."
        );
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert!(read(&user_file(&o)).contains("--isolated"));

        // One is enough: the entry shows it.
        click(cx, o.window, "mcp-add");
        assert_eq!(
            label(cx, o.window, "mcp-add-choice-0"),
            "Browser, Installed as \u{201c}browser\u{201d} \u{b7} User"
        );
        click(cx, o.window, "mcp-add-choice-0");
        assert!(cx.update(|cx| o.shell.read(cx).palette.is_none()));
        assert!(present(cx, o.window, "mcp-page"));
        let one = o.shell.update(cx, |s, _| s.mcp_rows().len());
        assert_eq!(one, 1);
    }

    #[gpui_kit::test]
    fn add_server_offers_no_workspace_without_a_file_and_esc_cancels(cx: &mut TestAppContext) {
        let o = crate::files::tests::open_proj(cx, |_| {});
        o.shell.update(cx, |shell, cx| {
            let places = shell.mcp_places();
            assert!(places.iter().all(|p| p.level != Level::Workspace));
            assert_eq!(places[0].label, "User");
            let _ = cx;
        });
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-mcp servers");
        click(cx, o.window, "mcp-add-row");
        assert!(present(cx, o.window, "mcp-add-title"));
        press(cx, &o, "escape");
        assert!(cx.update(|cx| o.shell.read(cx).palette.is_none()));
    }
}
