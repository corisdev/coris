//! MCP servers (`051`): the `mcp.servers` entries of the settings layers,
//! merged for one folder; the key the user trusts; what a session gets; and
//! the probe that lists a server's tools ([`probe`]). ACP's own types stay
//! in `acp.rs` (Principle V).
//!
//! Values may hold `${env:NAME}`, read from the login environment when a
//! server starts, and `${input:id}`, kept for the keychain spec. A resolved
//! value is never logged or shown: [`mask`] hides it in what a server
//! prints, and `Debug` prints `***` (Principle IV).

pub mod browser;
pub(crate) mod own;
mod probe;
pub mod session;

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::CommandLookup;

pub use probe::{PROBE_TIMEOUT, ProbeResult, ProbeState, Tool, probe};

/// The reason Coris gives when it refuses a turned-off tool (FR-008).
pub const TOOL_OFF_REASON: &str = "Turned off in Settings \u{203a} MCP servers";
/// What a name may hold (US3.4).
pub const NAME_RULE: &str = "Use letters, digits, - and _.";
const NO_COMMAND: &str = "Needs a command or a url.";
const BAD_URL: &str = "The url must start with http:// or https://.";

/// Where an HTTP server's messages go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Http,
    Sse,
}

/// One item of `mcp.servers`, as written (data-model.md `ServerEntry`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<Transport>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools_off: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

impl ServerEntry {
    /// "stdio", "HTTP" or "SSE", as the rows say.
    pub fn transport_label(&self) -> &'static str {
        match (&self.url, self.transport.unwrap_or_default()) {
            (None, _) => "stdio",
            (Some(_), Transport::Http) => "HTTP",
            (Some(_), Transport::Sse) => "SSE",
        }
    }

    /// The command and its arguments, or the URL.
    pub fn target(&self) -> String {
        match (&self.command, &self.url) {
            (Some(command), _) => std::iter::once(command.as_str())
                .chain(self.args.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            (None, Some(url)) => url.clone(),
            (None, None) => String::new(),
        }
    }

    /// Holds an `${input:…}` reference (the keychain spec).
    pub fn needs_value(&self) -> bool {
        self.env
            .values()
            .chain(self.headers.values())
            .any(|v| v.contains("${input:"))
    }

    fn defines(&self) -> bool {
        self.command.is_some() || self.url.is_some()
    }

    fn problem(&self) -> Option<String> {
        if !valid_name(&self.name) {
            return Some(NAME_RULE.into());
        }
        if self.command.is_some() == self.url.is_some() {
            return Some(NO_COMMAND.into());
        }
        if let Some(url) = &self.url
            && !is_http_url(url)
        {
            return Some(BAD_URL.into());
        }
        None
    }
}

/// The settings layer an entry comes from (data-model.md `Level`).
/// `Folder(root)` is `coris_settings::Scope::Project(root)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Level {
    User,
    Workspace,
    Folder(PathBuf),
}

impl Level {
    /// The chip on a row: User, Workspace, or the folder's name.
    pub fn label(&self) -> String {
        match self {
            Level::User => "User".into(),
            Level::Workspace => "Workspace".into(),
            Level::Folder(root) => root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.display().to_string()),
        }
    }

    /// Where its servers start: a folder's in that folder, the others in
    /// the workspace's first folder (FR-006).
    pub fn cwd<'a>(&'a self, first_folder: &'a Path) -> &'a Path {
        match self {
            Level::Folder(root) => root,
            _ => first_folder,
        }
    }
}

/// One layer's raw `mcp.servers`, broadest first in [`merge`].
#[derive(Debug, Clone)]
pub struct Layer<'a> {
    pub level: Level,
    /// The file it is read from; `None` for a workspace without a file.
    pub file: Option<PathBuf>,
    pub servers: Option<&'a Value>,
}

/// A server that applies to one folder, merged over the layers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// The entry that defines it, from the most specific layer that does.
    pub entry: ServerEntry,
    pub level: Level,
    pub file: Option<PathBuf>,
    pub enabled: bool,
    /// The layer whose `enabled` applies: the entry's own, or a more
    /// specific one that turns it off or on.
    pub switch: (Level, Option<PathBuf>),
    /// Why it cannot be used, such as "Needs a command or a url.".
    pub problem: Option<String>,
}

/// The servers of `layers` (broadest first) by name: the most specific
/// entry with a command or url wins, then a more specific entry of only
/// `name` and `enabled` turns it off or on. A second entry of a name in one
/// file, or an entry that cannot be used, is listed with its problem.
pub fn merge(layers: &[Layer<'_>]) -> Vec<Server> {
    let mut servers: Vec<Server> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for layer in layers {
        let Some(items) = layer.servers.and_then(Value::as_array) else {
            continue;
        };
        let mut in_file: Vec<&str> = Vec::new();
        for item in items {
            let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
            let problem_row = |entry: ServerEntry, problem: String| Server {
                entry,
                level: layer.level.clone(),
                file: layer.file.clone(),
                enabled: false,
                switch: (layer.level.clone(), layer.file.clone()),
                problem: Some(problem),
            };
            let entry = match serde_json::from_value::<ServerEntry>(item.clone()) {
                Ok(entry) => entry,
                Err(e) => {
                    let entry = ServerEntry {
                        name: name.to_owned(),
                        ..ServerEntry::default()
                    };
                    servers.push(problem_row(entry, format!("Invalid entry: {e}")));
                    continue;
                }
            };
            if in_file.contains(&name) {
                let file = layer
                    .file
                    .as_ref()
                    .map(|f| f.display().to_string())
                    .unwrap_or_else(|| layer.level.label());
                servers.push(problem_row(entry, format!("Duplicate name in {file}")));
                continue;
            }
            in_file.push(name);
            let switch = (layer.level.clone(), layer.file.clone());
            if entry.defines() {
                let server = Server {
                    enabled: entry.enabled.unwrap_or(true),
                    problem: entry.problem(),
                    entry,
                    level: layer.level.clone(),
                    file: layer.file.clone(),
                    switch,
                };
                match by_name.get(name) {
                    Some(&i) => servers[i] = server,
                    None => {
                        by_name.insert(name.to_owned(), servers.len());
                        servers.push(server);
                    }
                }
            } else if let Some(&i) = by_name.get(name) {
                if let Some(enabled) = entry.enabled {
                    servers[i].enabled = enabled;
                    servers[i].switch = switch;
                }
            } else {
                by_name.insert(name.to_owned(), servers.len());
                servers.push(problem_row(entry, NO_COMMAND.into()));
            }
        }
    }
    servers
}

/// What the user trusts (data-model.md `TrustKey`): the level and its file,
/// the name, what it runs or where it connects, and the environment and
/// headers as written. Any change to them asks again (FR-003).
pub fn trust_key(server: &Server) -> String {
    let (level, file) = match &server.level {
        Level::User => ("user", None),
        Level::Workspace => ("workspace", server.file.as_ref()),
        Level::Folder(_) => ("folder", server.file.as_ref()),
    };
    let root = match &server.level {
        Level::Folder(root) => Some(root),
        _ => None,
    };
    let e = &server.entry;
    serde_json::json!([
        level,
        root,
        file,
        e.name,
        e.command,
        e.args,
        e.url,
        e.url.as_ref().map(|_| e.transport.unwrap_or_default()),
        e.env,
        e.headers,
    ])
    .to_string()
}

/// What a row shows, in this order of precedence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Off,
    Problem(String),
    NotTrusted,
    /// An `${input:…}` reference (not supported yet).
    NeedsValue,
    /// Trusted and on, not probed yet.
    Unknown,
    Probe(ProbeState),
}

/// The status of `server`: Off › Problem › Not trusted › Needs a value ›
/// what its probe found.
pub fn status(server: &Server, trusted: bool, probe: Option<&ProbeState>) -> Status {
    if !server.enabled && server.problem.is_none() {
        return Status::Off;
    }
    if let Some(problem) = &server.problem {
        return Status::Problem(problem.clone());
    }
    if !trusted {
        return Status::NotTrusted;
    }
    if server.entry.needs_value() {
        return Status::NeedsValue;
    }
    probe.map_or(Status::Unknown, |p| Status::Probe(p.clone()))
}

/// A value that cannot be resolved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unresolved {
    #[error("{0} is not set.")]
    NotSet(String),
    #[error("Needs a value · not supported yet")]
    Input(String),
}

/// `${env:NAME}` replaced by `NAME` of `env`; `${input:…}` refused. Each
/// value put in is added to `secrets`, for [`mask`].
pub fn resolve(
    value: &str,
    env: &[(OsString, OsString)],
    secrets: &mut Vec<String>,
) -> Result<String, Unresolved> {
    let mut out = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let inner = &after[..end];
        if let Some(name) = inner.strip_prefix("env:") {
            let found = env
                .iter()
                .find(|(k, _)| k.to_str() == Some(name))
                .map(|(_, v)| v.to_string_lossy().into_owned())
                .ok_or_else(|| Unresolved::NotSet(name.to_owned()))?;
            if !found.is_empty() {
                secrets.push(found.clone());
            }
            out.push_str(&found);
        } else if let Some(id) = inner.strip_prefix("input:") {
            return Err(Unresolved::Input(id.to_owned()));
        } else {
            out.push_str(&rest[start..start + 3 + end]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// `line` with every value of `secrets` four characters or longer replaced
/// by `***`. Shorter values (`1`, `on`) would hide ordinary text.
pub fn mask(line: &str, secrets: &[String]) -> String {
    let mut secrets: Vec<&String> = secrets.iter().filter(|s| s.chars().count() >= 4).collect();
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let mut line = line.to_owned();
    for secret in secrets {
        line = line.replace(secret.as_str(), "***");
    }
    line
}

/// An entry's environment and headers, resolved.
#[derive(Clone, PartialEq, Eq)]
pub struct Resolved {
    pub env: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    /// The values put in, for [`mask`].
    pub secrets: Vec<String>,
}

impl std::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = |pairs: &[(String, String)]| {
            pairs
                .iter()
                .map(|(k, _)| format!("{k}=***"))
                .collect::<Vec<_>>()
        };
        f.debug_struct("Resolved")
            .field("env", &names(&self.env))
            .field("headers", &names(&self.headers))
            .finish_non_exhaustive()
    }
}

impl Resolved {
    pub fn mask(&self, line: &str) -> String {
        mask(line, &self.secrets)
    }
}

/// Resolves every `${…}` of an entry's environment and headers.
pub fn resolve_entry(
    entry: &ServerEntry,
    env: &[(OsString, OsString)],
) -> Result<Resolved, Unresolved> {
    let mut secrets = Vec::new();
    let mut pairs = |map: &BTreeMap<String, String>| {
        map.iter()
            .map(|(k, v)| Ok((k.clone(), resolve(v, env, &mut secrets)?)))
            .collect::<Result<Vec<_>, Unresolved>>()
    };
    let env_pairs = pairs(&entry.env)?;
    let headers = pairs(&entry.headers)?;
    Ok(Resolved {
        env: env_pairs,
        headers,
        secrets,
    })
}

/// The program of a stdio entry as an absolute path: a relative path with a
/// folder in it is taken from `cwd`, a bare name from the login `PATH`.
pub fn find_command(command: &str, cwd: &Path, lookup: &CommandLookup) -> Option<PathBuf> {
    let given = Path::new(command);
    if given.is_relative() && given.components().count() > 1 {
        return lookup.find(&cwd.join(given).to_string_lossy());
    }
    lookup.find(command)
}

/// How a session starts one server. `Debug` hides the values.
#[derive(Clone, PartialEq, Eq)]
pub enum Launch {
    Stdio {
        command: PathBuf,
        args: Vec<String>,
        env: Vec<(String, String)>,
    },
    Http {
        url: String,
        headers: Vec<(String, String)>,
    },
    Sse {
        url: String,
        headers: Vec<(String, String)>,
    },
}

impl std::fmt::Debug for Launch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = |pairs: &[(String, String)]| {
            pairs
                .iter()
                .map(|(k, _)| format!("{k}=***"))
                .collect::<Vec<_>>()
        };
        match self {
            Launch::Stdio { command, args, env } => f
                .debug_struct("Stdio")
                .field("command", command)
                .field("args", args)
                .field("env", &names(env))
                .finish(),
            Launch::Http { url, headers } => f
                .debug_struct("Http")
                .field("url", url)
                .field("headers", &names(headers))
                .finish(),
            Launch::Sse { url, headers } => f
                .debug_struct("Sse")
                .field("url", url)
                .field("headers", &names(headers))
                .finish(),
        }
    }
}

/// One server a session gets (data-model.md `LaunchServer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchServer {
    pub name: String,
    pub launch: Launch,
}

/// A server a session started with, as saved with it (data-model.md
/// `SessionServers`): its name and a fingerprint of its entry, without a
/// resolved value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionServer {
    pub name: String,
    pub fingerprint: String,
}

/// What one session gets: its servers, the tools turned off, and the record
/// saved with it. Set with `AgentProcess::set_mcp` before the session opens.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpLaunch {
    pub servers: Vec<LaunchServer>,
    /// `(server, tool)`.
    pub tools_off: Vec<(String, String)>,
    pub record: Vec<SessionServer>,
    /// Servers that apply but are not passed, with why.
    pub left_out: Vec<(String, String)>,
    /// The session also gets Coris's own server, with the tools for other
    /// sessions (`089`).
    pub own: bool,
    /// Its id for this opening of the session, set by the driver.
    pub own_id: Option<String>,
    /// The session's folder is not trusted, or the user did not allow what it
    /// brings: Claude Code leaves out the settings of the folder, with their
    /// hooks and MCP servers (`015` FR-017, `091` FR-008).
    pub restricted: bool,
    /// Files of the checkout, relative to it, that what runs there names. An
    /// edit of them asks (`091` FR-011).
    pub guarded: Vec<String>,
    /// Asked each time the session opens, unless it is `restricted`.
    pub brings: Option<Brings>,
    /// The folder is no longer what the user allowed, and the agent cannot
    /// leave out what it brings: the session does not open.
    pub refused: bool,
}

/// What the folder brings now, as the driver opens sessions again by itself,
/// long after Coris last looked (`091` R7).
#[derive(Clone)]
pub struct Brings {
    look: Arc<dyn Fn() -> Option<Vec<String>> + Send + Sync>,
    leaves_out: bool,
}

impl Brings {
    /// `look` gives [`McpLaunch::guarded`], or `None` when it is not what the
    /// user allowed. `leaves_out`: the agent can still be told to do without
    /// it. Codex cannot, which learns that when its process starts.
    pub fn new(
        leaves_out: bool,
        look: impl Fn() -> Option<Vec<String>> + Send + Sync + 'static,
    ) -> Self {
        let look = Arc::new(look);
        Self { look, leaves_out }
    }
}

impl std::fmt::Debug for Brings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Brings")
    }
}

impl PartialEq for Brings {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.look, &other.look)
    }
}

impl Eq for Brings {}

impl McpLaunch {
    /// Looks at the folder again, right before the session opens.
    pub(crate) fn look_again(&mut self) {
        let Some(brings) = self.brings.as_ref().filter(|_| !self.restricted) else {
            return;
        };
        match (brings.look)() {
            Some(guarded) => self.guarded = guarded,
            None => (self.restricted, self.refused) = (true, !brings.leaves_out),
        }
    }

    /// Without the HTTP or SSE servers an agent does not accept, and without
    /// Coris's own when it takes none over its connection.
    pub fn for_agent(&self, http: bool, sse: bool, own: bool) -> McpLaunch {
        let mut launch = self.clone();
        launch.own &= own;
        launch.servers.retain(|s| match s.launch {
            Launch::Stdio { .. } => true,
            Launch::Http { .. } => http,
            Launch::Sse { .. } => sse,
        });
        launch
    }

    /// The tool names Claude Code hides (research R2).
    pub fn disallowed(&self) -> Vec<String> {
        self.tools_off
            .iter()
            .map(|(server, tool)| format!("mcp__{}__{}", normalize(server), normalize(tool)))
            .collect()
    }

    /// The turned-off tool a call's title names, in the forms agents use
    /// (research R3): `mcp__s__t`, `s/t`, `s.t` or `s: t`.
    pub fn turned_off(&self, title: &str) -> Option<&(String, String)> {
        let tokens: Vec<&str> = title
            .split_whitespace()
            .map(|t| t.trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | '(' | ')' | ',')))
            .collect();
        self.tools_off.iter().find(|(server, tool)| {
            let prefixed = format!("mcp__{}__{}", normalize(server), normalize(tool));
            title.contains(&prefixed)
                || title.contains(&format!("{server}: {tool}"))
                || tokens
                    .iter()
                    .any(|t| *t == format!("{server}/{tool}") || *t == format!("{server}.{tool}"))
        })
    }
}

/// What a session gets from `servers`: those on, without a problem, trusted,
/// with every value set and a program found (FR-007). Stdio servers start in
/// their level's folder ([`Level::cwd`]).
pub fn launch(
    servers: &[Server],
    trusted: impl Fn(&Server) -> bool,
    env: &[(OsString, OsString)],
    lookup: &CommandLookup,
    first_folder: &Path,
) -> McpLaunch {
    let mut out = McpLaunch::default();
    for server in servers {
        let e = &server.entry;
        if !server.enabled || server.problem.is_some() {
            continue;
        }
        let mut leave = |reason: String| out.left_out.push((e.name.clone(), reason));
        if e.name == crate::between::SERVER {
            leave("The name is Coris\u{2019}s own".into());
            continue;
        }
        if !trusted(server) {
            leave("Not trusted".into());
            continue;
        }
        let resolved = match resolve_entry(e, env) {
            Ok(resolved) => resolved,
            Err(why) => {
                leave(why.to_string());
                continue;
            }
        };
        let how = match (&e.command, &e.url) {
            (Some(command), _) => {
                let cwd = server.level.cwd(first_folder);
                let Some(path) = find_command(command, cwd, lookup) else {
                    leave(format!("{command} was not found."));
                    continue;
                };
                Launch::Stdio {
                    command: path,
                    args: e.args.clone(),
                    env: resolved.env,
                }
            }
            (None, Some(url)) => match e.transport.unwrap_or_default() {
                Transport::Http => Launch::Http {
                    url: url.clone(),
                    headers: resolved.headers,
                },
                Transport::Sse => Launch::Sse {
                    url: url.clone(),
                    headers: resolved.headers,
                },
            },
            (None, None) => continue,
        };
        out.servers.push(LaunchServer {
            name: e.name.clone(),
            launch: how,
        });
        out.tools_off
            .extend(e.tools_off.iter().map(|t| (e.name.clone(), t.clone())));
        out.record.push(SessionServer {
            name: e.name.clone(),
            fingerprint: fingerprint(server),
        });
    }
    out
}

/// A stable hash (FNV-1a, 64 bits) of what a server runs and the tools it
/// hides, as written: equal across Coris versions, with no value in it.
fn fingerprint(server: &Server) -> String {
    let text = format!(
        "{}\u{0}{}",
        trust_key(server),
        serde_json::json!(server.entry.tools_off)
    );
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// How the servers that apply now differ from those a session started with
/// (US7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServersChanged {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// In both, with a different entry or tools.
    pub changed: Vec<String>,
}

impl ServersChanged {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// `now` against `started`, names in `now`'s order then `started`'s.
pub fn servers_changed(started: &[SessionServer], now: &[SessionServer]) -> ServersChanged {
    let mut diff = ServersChanged::default();
    for s in now {
        match started.iter().find(|o| o.name == s.name) {
            None => diff.added.push(s.name.clone()),
            Some(o) if o.fingerprint != s.fingerprint => diff.changed.push(s.name.clone()),
            Some(_) => {}
        }
    }
    for o in started {
        if !now.iter().any(|s| s.name == o.name) {
            diff.removed.push(o.name.clone());
        }
    }
    diff
}

/// A call of a server's tool, as a step names it (`088` data-model.md
/// `McpCall`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCall {
    pub server: String,
    pub tool: String,
    /// The address or text it was given, on one line; may be empty.
    #[serde(default)]
    pub detail: String,
}

/// The longest detail kept.
const DETAIL_MAX: usize = 500;

impl McpCall {
    /// From Claude Code's `mcp__<server>__<tool>`, or an input of the form
    /// `{server, tool, arguments}`, as Codex sends it (`088` R2).
    pub(crate) fn read(name: Option<&str>, input: Option<&Value>) -> Option<Self> {
        let named = name
            .and_then(|n| n.strip_prefix("mcp__")?.split_once("__"))
            .map(|(server, tool)| (server.to_owned(), tool.to_owned()));
        let (server, tool) = named.or_else(|| {
            let input = input?;
            input.get("arguments")?;
            let text = |key: &str| Some(input.get(key)?.as_str()?.to_owned());
            Some((text("server")?, text("tool")?))
        })?;
        Some(McpCall {
            server,
            tool,
            detail: String::new(),
        })
    }

    /// What the call's input says in a few words: the address, what it acts
    /// on, or its first text. `None` when it has none yet.
    pub(crate) fn detail_of(input: &Value) -> Option<String> {
        let input = input
            .get("arguments")
            .filter(|_| input.get("server").is_some())
            .unwrap_or(input)
            .as_object()?;
        let text = |key: &str| input.get(key)?.as_str().filter(|t| !t.trim().is_empty());
        let detail = match (text("url"), text("element"), text("text")) {
            (Some(url), ..) => ["http://", "https://"]
                .iter()
                .find_map(|p| url.strip_prefix(p))
                .unwrap_or(url)
                .trim_end_matches('/')
                .to_owned(),
            (_, Some(element), Some(text)) => format!("{element}: {text}"),
            (_, Some(one), None) | (_, None, Some(one)) => one.to_owned(),
            _ => ["key", "query"]
                .into_iter()
                .find_map(text)
                .or_else(|| input.keys().find_map(|k| text(k)))?
                .to_owned(),
        };
        Some(crate::short_line(&detail, DETAIL_MAX))
    }

    /// A tool that takes a picture of the page.
    pub fn is_screenshot(&self) -> bool {
        self.tool.contains("screenshot")
    }

    /// "browser · navigate": the tool without the server's name before
    /// it.
    pub fn label(&self) -> String {
        let tool = self
            .tool
            .strip_prefix(&self.server)
            .and_then(|t| t.strip_prefix(['_', '-']))
            .filter(|t| !t.is_empty())
            .unwrap_or(&self.tool);
        format!("{} · {tool}", self.server)
    }
}

/// What Claude Code puts in tool names: anything but `[A-Za-z0-9_-]`
/// becomes `_`.
fn normalize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn is_http_url(url: &str) -> bool {
    ["http://", "https://"]
        .iter()
        .any(|p| url.strip_prefix(p).is_some_and(|rest| !rest.is_empty()))
}

/// The types of server Add server offers (US3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddKind {
    /// A command, filled in for the user ([`browser::COMMAND`], `088`).
    Browser,
    Command,
    Http,
    Npm,
    Pip,
    Docker,
}

/// The entry Add server writes from step 2's input and step 3's name: never
/// an `env` or a header (contract).
pub fn entry_from(kind: AddKind, input: &str, name: &str) -> Result<ServerEntry, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err(match kind {
            AddKind::Command | AddKind::Browser => "Enter a command.",
            AddKind::Http => "Enter a URL.",
            AddKind::Npm | AddKind::Pip => "Enter a package.",
            AddKind::Docker => "Enter an image.",
        }
        .into());
    }
    let run = |program: &str, before: &[&str]| -> (String, Vec<String>) {
        let args = before.iter().map(|s| (*s).to_owned());
        (
            program.to_owned(),
            args.chain(split_command(input)).collect(),
        )
    };
    let (command, args): (String, Vec<String>) = match kind {
        AddKind::Http => {
            if !is_http_url(input) {
                return Err(BAD_URL.into());
            }
            return Ok(ServerEntry {
                name: name.to_owned(),
                url: Some(input.to_owned()),
                transport: Some(Transport::Http),
                ..ServerEntry::default()
            });
        }
        AddKind::Command | AddKind::Browser => {
            let mut words = split_command(input).into_iter();
            let program = words.next().unwrap_or_default();
            (program, words.collect())
        }
        AddKind::Npm => run("npx", &["-y"]),
        AddKind::Pip => run("uvx", &[]),
        AddKind::Docker => run("docker", &["run", "-i", "--rm"]),
    };
    Ok(ServerEntry {
        name: name.to_owned(),
        command: Some(command),
        args,
        ..ServerEntry::default()
    })
}

/// Step 3's name, from the package, the command or the host.
pub fn default_name(kind: AddKind, input: &str) -> String {
    let words = split_command(input.trim());
    let first = words.first().map(String::as_str).unwrap_or_default();
    let base = match kind {
        AddKind::Browser => browser::NAME.to_owned(),
        AddKind::Http => {
            let host = first
                .split("://")
                .nth(1)
                .unwrap_or(first)
                .split(['/', ':', '?'])
                .next()
                .unwrap_or_default();
            let labels: Vec<&str> = host.split('.').collect();
            labels
                .iter()
                .find(|l| !matches!(**l, "www" | "mcp" | "api"))
                .copied()
                .unwrap_or(host)
                .to_owned()
        }
        AddKind::Npm | AddKind::Pip | AddKind::Docker => package_name(first),
        AddKind::Command => {
            let package = matches!(
                Path::new(first).file_name().and_then(|n| n.to_str()),
                Some("npx" | "uvx" | "pipx" | "bunx" | "docker")
            );
            let word = if package {
                words
                    .iter()
                    .skip(1)
                    .find(|w| !w.starts_with('-') && !matches!(w.as_str(), "run" | "exec"))
                    .map(String::as_str)
                    .unwrap_or(first)
            } else {
                first
            };
            if package {
                package_name(word)
            } else {
                Path::new(word)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            }
        }
    };
    let name: String = base
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    name.trim_matches('-').to_owned()
}

/// `@scope/pkg@1.2` → `pkg`; `org/image:1.4` → `image`; `pkg==1.0` → `pkg`.
fn package_name(spec: &str) -> String {
    let last = spec.rsplit('/').next().unwrap_or(spec);
    let last = last
        .split(['@', ':', '=', '<', '>', '['])
        .find(|s| !s.is_empty());
    last.unwrap_or_default().to_owned()
}

/// Step 3's check: the name rule, then a name already saved at that level.
pub fn check_name(name: &str, taken: &[String]) -> Result<(), String> {
    if !valid_name(name) {
        return Err(NAME_RULE.into());
    }
    if taken.iter().any(|t| t == name) {
        return Err(format!("\u{201c}{name}\u{201d} is already saved there."));
    }
    Ok(())
}

/// Words of a command line: whitespace apart, with single or double quotes
/// keeping spaces.
pub fn split_command(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// `list` (a layer's raw `mcp.servers`) with the entry named `name` edited
/// in place, other entries and keys kept; an entry of only `name` is added
/// when there is none (to turn off a broader one).
pub fn with_entry(
    list: Option<&Value>,
    name: &str,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Value {
    let mut items = list.and_then(Value::as_array).cloned().unwrap_or_default();
    let found = items
        .iter_mut()
        .find(|i| i.get("name").and_then(Value::as_str) == Some(name));
    match found.and_then(Value::as_object_mut) {
        Some(object) => edit(object),
        None => {
            let mut object = serde_json::Map::new();
            object.insert("name".into(), Value::String(name.to_owned()));
            edit(&mut object);
            items.push(Value::Object(object));
        }
    }
    Value::Array(items)
}

/// `list` without its entries named `name`.
pub fn without_entry(list: Option<&Value>, name: &str) -> Value {
    let mut items = list.and_then(Value::as_array).cloned().unwrap_or_default();
    items.retain(|i| i.get("name").and_then(Value::as_str) != Some(name));
    Value::Array(items)
}

/// `list` with `entry` added at the end.
pub fn with_added(list: Option<&Value>, entry: &ServerEntry) -> Value {
    let mut items = list.and_then(Value::as_array).cloned().unwrap_or_default();
    items.push(serde_json::to_value(entry).unwrap_or(Value::Null));
    Value::Array(items)
}

#[cfg(test)]
mod tests;
