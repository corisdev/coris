//! Coris's own decisions on agents' permission requests (`015`): the
//! `permissions` settings of each layer, merged so that only the user and a
//! trusted folder may allow more (FR-014), and the decision on one request
//! (FR-006). Anything uncertain falls back to asking the user.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::PermissionKind;

/// The default mode for sessions (US1.2).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Ask,
    AcceptEdits,
    Auto,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Ask, Mode::AcceptEdits, Mode::Auto];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Ask => "ask",
            Mode::AcceptEdits => "accept_edits",
            Mode::Auto => "auto",
        }
    }

    /// Higher is stricter.
    fn strictness(self) -> u8 {
        match self {
            Mode::Auto => 0,
            Mode::AcceptEdits => 1,
            Mode::Ask => 2,
        }
    }

    /// True when `self` lets the agent do more than `other`.
    pub fn looser_than(self, other: Mode) -> bool {
        self.strictness() < other.strictness()
    }
}

/// What an action may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Allow,
    Ask,
    Deny,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Allow, Level::Ask, Level::Deny];

    pub fn key(self) -> &'static str {
        match self {
            Level::Allow => "allow",
            Level::Ask => "ask",
            Level::Deny => "deny",
        }
    }

    fn strictness(self) -> u8 {
        match self {
            Level::Allow => 0,
            Level::Ask => 1,
            Level::Deny => 2,
        }
    }

    pub fn looser_than(self, other: Level) -> bool {
        self.strictness() < other.strictness()
    }

    fn stricter(self, other: Level) -> Level {
        if other.strictness() > self.strictness() {
            other
        } else {
            self
        }
    }
}

/// The kinds of action of the page (US1.3): six an agent asks for, and four
/// between sessions, which Coris decides itself (`089`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Read,
    Edit,
    RunCommand,
    Network,
    OutsideWorkspace,
    GitPush,
    SessionRead,
    SessionMessage,
    SessionRename,
    SessionArchive,
    SessionSplit,
}

impl Action {
    pub const COUNT: usize = 11;

    pub const ALL: [Action; Action::COUNT] = [
        Action::Read,
        Action::Edit,
        Action::RunCommand,
        Action::Network,
        Action::OutsideWorkspace,
        Action::GitPush,
        Action::SessionRead,
        Action::SessionMessage,
        Action::SessionRename,
        Action::SessionArchive,
        Action::SessionSplit,
    ];

    /// About other sessions, not about files and commands.
    pub fn between_sessions(self) -> bool {
        matches!(
            self,
            Action::SessionRead
                | Action::SessionMessage
                | Action::SessionRename
                | Action::SessionArchive
                | Action::SessionSplit
        )
    }

    /// Asks each time: Allow cannot be set, and no mode turns it on (`089`
    /// FR-007, `090` FR-003).
    pub fn never_allow(self) -> bool {
        matches!(
            self,
            Action::SessionMessage | Action::SessionArchive | Action::SessionSplit
        )
    }

    pub fn key(self) -> &'static str {
        match self {
            Action::Read => "read",
            Action::Edit => "edit",
            Action::RunCommand => "run_command",
            Action::Network => "network",
            Action::OutsideWorkspace => "outside_workspace",
            Action::GitPush => "git_push",
            Action::SessionRead => "session_read",
            Action::SessionMessage => "session_message",
            Action::SessionRename => "session_rename",
            Action::SessionArchive => "session_archive",
            Action::SessionSplit => "session_split",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Read => "Read files in the workspace",
            Action::Edit => "Edit files in the workspace",
            Action::RunCommand => "Run terminal commands",
            Action::Network => "Use the network",
            Action::OutsideWorkspace => "Read or write outside the workspace",
            Action::GitPush => "Push to a remote",
            Action::SessionRead => "List and read sessions",
            Action::SessionMessage => "Send messages to sessions",
            Action::SessionRename => "Rename sessions",
            Action::SessionArchive => "Archive sessions",
            Action::SessionSplit => "Split work into sessions",
        }
    }

    fn index(self) -> usize {
        Action::ALL.iter().position(|a| *a == self).expect("listed")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Allow,
    Deny,
}

/// A command rule as written in a layer. `folder` pins a user-layer rule
/// to one folder ("Allow always", research R9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub kind: RuleKind,
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<PathBuf>,
}

/// The `permissions` object of one layer; `None` leaves the value of the
/// layers before it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionLayer {
    pub mode: Option<Mode>,
    pub actions: [Option<Level>; Action::COUNT],
    pub rules: Vec<Rule>,
}

impl PermissionLayer {
    /// Reads a layer's `permissions` value field by field. A mode or an
    /// action that does not read counts as Ask; a rule that does not read is
    /// left out. Each is reported as a problem.
    pub fn parse(value: &Value) -> (PermissionLayer, Vec<String>) {
        let mut layer = PermissionLayer::default();
        let mut problems = Vec::new();
        let Value::Object(table) = value else {
            problems.push("permissions: must be an object".to_owned());
            return (layer, problems);
        };
        if let Some(v) = table.get("mode") {
            layer.mode = Some(serde_json::from_value(v.clone()).unwrap_or_else(|_| {
                problems.push(format!("permissions.mode: unknown value {v}"));
                Mode::Ask
            }));
        }
        for action in Action::ALL {
            if let Some(v) = table.get(action.key()) {
                let level = serde_json::from_value(v.clone()).unwrap_or_else(|_| {
                    problems.push(format!("permissions.{}: unknown value {v}", action.key()));
                    Level::Ask
                });
                layer.actions[action.index()] = Some(match level {
                    Level::Allow if action.never_allow() => {
                        problems.push(format!("permissions.{}: cannot be allowed", action.key()));
                        Level::Ask
                    }
                    level => level,
                });
            }
        }
        match table.get("rules") {
            None => {}
            Some(Value::Array(rules)) => {
                for (i, v) in rules.iter().enumerate() {
                    match serde_json::from_value::<Rule>(v.clone()) {
                        Ok(rule) if !rule.pattern.trim().is_empty() => layer.rules.push(Rule {
                            pattern: rule.pattern.trim().to_owned(),
                            ..rule
                        }),
                        Ok(_) => problems.push(format!("permissions.rules[{i}]: empty pattern")),
                        Err(e) => problems.push(format!("permissions.rules[{i}]: {e}")),
                    }
                }
            }
            Some(_) => problems.push("permissions.rules: must be a list".to_owned()),
        }
        (layer, problems)
    }
}

/// Which layer a [`PermissionLayer`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerSource {
    User,
    Workspace,
    Folder {
        trusted: bool,
    },
    /// A folder added to a session of another one (`085` FR-017).
    Added,
}

/// Whether a layer may let the agent do more than the layers before it:
/// only the user's own settings and a trusted folder's (FR-014).
pub fn may_loosen(source: LayerSource) -> bool {
    matches!(
        source,
        LayerSource::User | LayerSource::Folder { trusted: true }
    )
}

/// The mode, actions and rule patterns that apply at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionValues {
    pub mode: Mode,
    pub actions: [Level; Action::COUNT],
    pub allow: Vec<String>,
    pub deny: Vec<String>,
}

impl Default for PermissionValues {
    /// A new user's values (research R5).
    fn default() -> Self {
        let mut actions = [Level::Ask; Action::COUNT];
        actions[Action::Read.index()] = Level::Allow;
        actions[Action::OutsideWorkspace.index()] = Level::Deny;
        PermissionValues {
            mode: Mode::Ask,
            actions,
            allow: Vec::new(),
            deny: Vec::new(),
        }
    }
}

impl PermissionValues {
    /// Merges `layers` (user, workspace, folder, in that order) over the
    /// defaults. A layer that may not loosen only makes values stricter, and
    /// its Allow rules are ignored. A user rule pinned to a folder applies
    /// only when `folder` is that folder.
    pub fn combine(layers: &[(LayerSource, PermissionLayer)], folder: Option<&Path>) -> Self {
        let mut values = PermissionValues::default();
        for (source, layer) in layers {
            values.add(*source, layer, folder);
        }
        values
    }

    fn add(&mut self, source: LayerSource, layer: &PermissionLayer, folder: Option<&Path>) {
        let loosen = may_loosen(source);
        if let Some(mode) = layer.mode
            && (loosen || !mode.looser_than(self.mode))
        {
            self.mode = mode;
        }
        for (i, level) in layer.actions.iter().enumerate() {
            if let Some(level) = *level {
                self.actions[i] = if loosen {
                    level
                } else {
                    self.actions[i].stricter(level)
                };
            }
        }
        for rule in &layer.rules {
            let applies = match (&rule.folder, source) {
                (Some(pinned), LayerSource::User) => folder == Some(pinned.as_path()),
                _ => true,
            };
            if !applies {
                continue;
            }
            let list = match rule.kind {
                RuleKind::Deny => &mut self.deny,
                RuleKind::Allow if loosen => &mut self.allow,
                RuleKind::Allow => continue,
            };
            if !list.contains(&rule.pattern) {
                list.push(rule.pattern.clone());
            }
        }
    }

    pub fn level(&self, action: Action) -> Level {
        self.actions[action.index()]
    }

    /// The same values with a mode that is at most as loose: a part of a
    /// split keeps the mode the user saw on its card (`090` FR-008).
    pub fn at_most(mut self, mode: Option<Mode>) -> Self {
        if let Some(mode) = mode
            && self.mode.looser_than(mode)
        {
            self.mode = mode;
        }
        self
    }

    /// What Coris does with a call of its own tools (`089`): the level once
    /// the mode is applied, and never Allow where that cannot be.
    pub fn for_sessions(&self, action: Action) -> Level {
        match effective(self.mode, action, self.level(action)) {
            Level::Allow if action.never_allow() => Level::Ask,
            level => level,
        }
    }
}

/// Everything a session's requests are decided with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    pub values: PermissionValues,
    /// The workspace folders, each with whether it is trusted.
    pub roots: Vec<(PathBuf, bool)>,
    /// Where the session's commands run.
    pub workdir: PathBuf,
    pub workdir_trusted: bool,
    /// Files that what a folder brings names, such as the script of a hook:
    /// an edit of one asks in every mode (`091` FR-011).
    pub guarded: Vec<PathBuf>,
}

impl Default for Policy {
    /// Before Coris knows the settings: every request asks.
    fn default() -> Self {
        Policy {
            values: PermissionValues {
                mode: Mode::Ask,
                actions: [Level::Ask; Action::COUNT],
                allow: Vec::new(),
                deny: Vec::new(),
            },
            roots: Vec::new(),
            workdir: PathBuf::new(),
            // Nothing is known yet: ask rather than refuse.
            workdir_trusted: true,
            guarded: Vec::new(),
        }
    }
}

impl Policy {
    /// A draft's session (`031`): every request is refused, none waits for
    /// the user.
    pub fn deny_all() -> Self {
        Policy {
            values: PermissionValues {
                mode: Mode::Ask,
                actions: [Level::Deny; Action::COUNT],
                allow: Vec::new(),
                deny: Vec::new(),
            },
            ..Policy::default()
        }
    }

    /// The trusted folder `root` was added to the session: its files count
    /// as the session's own, and its settings hold for the whole session
    /// where they are stricter, as which folder a command touches cannot be
    /// known (`085` R11).
    pub fn add_folder(&mut self, root: PathBuf, layer: &PermissionLayer) {
        self.values.add(LayerSource::Added, layer, None);
        if !self.roots.iter().any(|(r, _)| *r == root) {
            self.roots.push((root, true));
        }
    }
}

/// One permission request, in Coris's terms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub kind: PermissionKind,
    pub command: Option<String>,
    /// Absolute, or relative to the session's workdir.
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow { reason: String },
    Ask,
    Deny { reason: String },
}

impl Policy {
    /// FR-006, in order: Deny rules and actions set to Deny; restricted
    /// folders; edits of what a folder brings for agents, which ask (`091`);
    /// Allow rules; the mode over the actions; else ask.
    pub fn decide(&self, call: &Call) -> Decision {
        let values = &self.values;
        let base = match call.kind {
            PermissionKind::Read => Action::Read,
            PermissionKind::Edit => Action::Edit,
            PermissionKind::Fetch => Action::Network,
            PermissionKind::Command => Action::RunCommand,
            PermissionKind::Other | PermissionKind::Plan
                if Action::ALL
                    .iter()
                    .filter(|a| !a.between_sessions())
                    .all(|a| values.level(*a) == Level::Deny) =>
            {
                return Decision::Deny {
                    reason: "Refused: every action is set to Deny".into(),
                };
            }
            PermissionKind::Other | PermissionKind::Plan => return Decision::Ask,
        };
        let paths: Vec<PathBuf> = call
            .paths
            .iter()
            .map(|p| normalize(&self.workdir.join(p)))
            .collect();
        let split = match (call.kind, &call.command) {
            (PermissionKind::Command, Some(line)) => Some(split_command(line)),
            _ => None,
        };
        let mut actions = vec![base];
        if let Some(split) = &split
            && split.commands.iter().any(|c| is_push(c))
        {
            actions.push(Action::GitPush);
        }
        if paths.iter().any(|p| !self.inside_workspace(p)) {
            actions.push(Action::OutsideWorkspace);
        }

        // 1. Deny rules, then actions set to Deny.
        if let Some(split) = &split {
            for command in split.commands.iter().chain(&split.inner) {
                if let Some(pattern) = values.deny.iter().find(|p| matches(p, command)) {
                    return Decision::Deny {
                        reason: format!("Refused by rule `{pattern}`"),
                    };
                }
            }
        }
        if let Some(action) = actions.iter().find(|a| values.level(**a) == Level::Deny) {
            return Decision::Deny {
                reason: format!("Refused: {} is set to Deny", action.label()),
            };
        }

        // 2. Restricted folders: nothing is edited or executed there.
        if matches!(call.kind, PermissionKind::Edit | PermissionKind::Command)
            && let Some(folder) = self.restricted(call.kind, &paths)
        {
            return Decision::Deny {
                reason: format!("{folder} is restricted. Trust it in Settings › Permissions"),
            };
        }

        // 3. What agents run by themselves is not changed behind the user.
        if call.kind == PermissionKind::Edit && paths.iter().any(|p| self.is_guarded(p)) {
            return Decision::Ask;
        }

        // 4. Allow rules: every command of a plain line must match one.
        if let Some(split) = &split
            && !split.opaque
            && !split.commands.is_empty()
        {
            let matched: Option<Vec<&String>> = split
                .commands
                .iter()
                .map(|c| values.allow.iter().find(|p| matches(p, c)))
                .collect();
            if let Some(mut patterns) = matched {
                patterns.dedup();
                let list: Vec<String> = patterns.iter().map(|p| format!("`{p}`")).collect();
                return Decision::Allow {
                    reason: format!("Allowed by rule {}", list.join(", ")),
                };
            }
        }

        // 5. The mode over the actions.
        let level = actions
            .iter()
            .map(|a| effective(values.mode, *a, values.level(*a)))
            .fold(Level::Allow, Level::stricter);
        match level {
            Level::Allow => Decision::Allow {
                reason: match values.mode {
                    Mode::Auto => "Allowed: mode Auto".to_owned(),
                    Mode::AcceptEdits if base == Action::Edit => {
                        "Allowed: mode Accept edits".to_owned()
                    }
                    _ => format!("Allowed: {} is set to Allow", base.label()),
                },
            },
            Level::Ask => Decision::Ask,
            Level::Deny => Decision::Deny {
                reason: format!("Refused: {} is set to Deny", base.label()),
            },
        }
    }

    fn inside_workspace(&self, path: &Path) -> bool {
        path.starts_with(&self.workdir) || self.roots.iter().any(|(r, _)| path.starts_with(r))
    }

    fn is_guarded(&self, path: &Path) -> bool {
        // A worktree may itself be somewhere under `.claude`.
        let tops = self.roots.iter().map(|(root, _)| root);
        let tops = tops.chain([&self.workdir]).filter(|t| path.starts_with(t));
        let top = tops.max_by_key(|t| t.components().count());
        let inside = top.and_then(|t| path.strip_prefix(t).ok()).unwrap_or(path);
        brings(inside) || self.guarded.iter().any(|g| g == path)
    }

    /// The name of the restricted folder an edit or a command would touch.
    fn restricted(&self, kind: PermissionKind, paths: &[PathBuf]) -> Option<String> {
        let name = |p: &Path| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        };
        let workdir_name = || {
            // A worktree session takes its folder's name from its root.
            self.roots
                .iter()
                .find(|(r, _)| self.workdir.starts_with(r))
                .map(|(r, _)| name(r))
                .unwrap_or_else(|| name(&self.workdir))
        };
        if kind == PermissionKind::Command || paths.is_empty() {
            return (!self.workdir_trusted).then(workdir_name);
        }
        for path in paths {
            // The most specific root that holds the path decides.
            let root = self
                .roots
                .iter()
                .filter(|(r, _)| path.starts_with(r))
                .max_by_key(|(r, _)| r.components().count());
            match root {
                Some((r, false)) if !path.starts_with(&self.workdir) => return Some(name(r)),
                _ if path.starts_with(&self.workdir) && !self.workdir_trusted => {
                    return Some(workdir_name());
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether agents take what they run or may do from this file of a folder
/// (`091` R2). Letters count as equal in either case, as most disks of a Mac
/// have it.
fn brings(path: &Path) -> bool {
    let names: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
        .collect();
    names.iter().enumerate().any(|(at, name)| {
        let next = names.get(at + 1).map(String::as_str);
        match name.as_str() {
            ".codex" | ".agents" => true,
            ".mcp.json" => next.is_none(),
            ".coris" => next == Some("settings.json"),
            ".claude" => matches!(
                next,
                Some("settings.json" | "settings.local.json" | "skills" | "commands" | "agents")
            ),
            _ => false,
        }
    })
}

/// An action's level once the mode is applied (FR-012).
fn effective(mode: Mode, action: Action, level: Level) -> Level {
    match (mode, level) {
        (_, Level::Deny) => Level::Deny,
        (Mode::Auto, _) => Level::Allow,
        (Mode::AcceptEdits, Level::Ask) if action == Action::Edit => Level::Allow,
        (Mode::Ask, Level::Allow)
            if matches!(action, Action::Edit | Action::RunCommand | Action::GitPush) =>
        {
            Level::Ask
        }
        _ => level,
    }
}

fn is_push(command: &str) -> bool {
    let mut words = command.split_whitespace();
    words.next() == Some("git") && words.next() == Some("push")
}

/// Removes `.` and folds `..` without touching the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// A request's path as the disk names it, so it compares with canonical
/// roots: canonical when it exists, else its parent made canonical, else
/// only normalized.
pub fn resolve_path(workdir: &Path, path: &Path) -> PathBuf {
    let joined = normalize(&workdir.join(path));
    if let Ok(canonical) = joined.canonicalize() {
        return canonical;
    }
    match (joined.parent(), joined.file_name()) {
        (Some(parent), Some(name)) => parent
            .canonicalize()
            .map(|p| p.join(name))
            .unwrap_or(joined),
        _ => joined,
    }
}

/// A command line cut into its commands (research R7).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Split {
    /// The top-level commands, whitespace collapsed.
    pub commands: Vec<String>,
    /// The line holds command substitution or a subshell: it never matches
    /// an Allow rule.
    pub opaque: bool,
    /// The commands inside substitutions and subshells, for Deny rules.
    pub inner: Vec<String>,
}

/// Splits a line on `&&`, `||`, `;`, `|`, `&` and newlines outside quotes.
pub fn split_command(line: &str) -> Split {
    let chars: Vec<char> = line.chars().collect();
    let mut split = Split::default();
    let mut current = String::new();
    let mut i = 0;
    let mut single = false;
    let mut double = false;
    let flush = |current: &mut String, split: &mut Split| {
        let command = collapse(current);
        if !command.is_empty() {
            split.commands.push(command);
        }
        current.clear();
    };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if single {
            current.push(c);
            single = c != '\'';
            i += 1;
            continue;
        }
        if c == '\\' {
            current.push(c);
            if let Some(n) = next {
                current.push(n);
            }
            i += 2;
            continue;
        }
        // Substitutions open inside double quotes too.
        let opens = match (c, next) {
            ('$', Some('(')) => Some(2),
            ('<' | '>', Some('(')) if !double => Some(2),
            ('(', _) if !double && current.trim().is_empty() => Some(1),
            _ => None,
        };
        if let Some(skip) = opens {
            let (inner, end) = until_close(&chars, i + skip, ')');
            split.opaque = true;
            add_inner(&mut split, &inner);
            current.extend(&chars[i..end.min(chars.len())]);
            i = end;
            continue;
        }
        if c == '`' {
            let (inner, end) = until_close(&chars, i + 1, '`');
            split.opaque = true;
            add_inner(&mut split, &inner);
            current.extend(&chars[i..end.min(chars.len())]);
            i = end;
            continue;
        }
        if double {
            current.push(c);
            double = c != '"';
            i += 1;
            continue;
        }
        match c {
            '\'' => {
                single = true;
                current.push(c);
            }
            '"' => {
                double = true;
                current.push(c);
            }
            '&' | '|' => {
                flush(&mut current, &mut split);
                if next == Some(c) {
                    i += 1;
                }
            }
            ';' | '\n' => flush(&mut current, &mut split),
            _ => current.push(c),
        }
        i += 1;
    }
    flush(&mut current, &mut split);
    split
}

/// The text from `start` to the closing `close` (nesting parentheses), and
/// the index after it.
fn until_close(chars: &[char], start: usize, close: char) -> (String, usize) {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut i = start;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '\'' || (c == '"' && close != '"') => quote = Some(c),
            None if c == '\\' => i += 1,
            None if c == close && depth == 0 => {
                return (chars[start..i].iter().collect(), i + 1);
            }
            None if c == '(' && close == ')' => depth += 1,
            None if c == ')' && close == ')' => depth = depth.saturating_sub(1),
            None => {}
        }
        i += 1;
    }
    (
        chars[start.min(chars.len())..].iter().collect(),
        chars.len(),
    )
}

fn add_inner(split: &mut Split, text: &str) {
    let nested = split_command(text);
    split.inner.extend(nested.commands);
    split.inner.extend(nested.inner);
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `pattern` matches the whole `command`: `*` matches any text, and
/// a trailing ` *` also matches nothing (`cargo test *` matches
/// `cargo test`).
pub fn matches(pattern: &str, command: &str) -> bool {
    let pattern = collapse(pattern);
    let command = collapse(command);
    if let Some(stem) = pattern.strip_suffix(" *")
        && !stem.contains('*')
        && stem == command
    {
        return true;
    }
    glob(&pattern, &command)
}

fn glob(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !text.starts_with(first) || text.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &text[first.len()..];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// The Allow rules "Allow always" adds for a command line: per command,
/// its first word and, when it is not an option or a path, its second,
/// then ` *`. A line with substitutions adds none.
pub fn always_rules(line: &str) -> Vec<String> {
    let split = split_command(line);
    if split.opaque {
        return Vec::new();
    }
    let mut rules = Vec::new();
    for command in &split.commands {
        let mut words = command.split_whitespace();
        let Some(first) = words.next() else {
            continue;
        };
        let rule = match words.next() {
            Some(second) if !second.starts_with('-') && !second.contains('/') => {
                format!("{first} {second} *")
            }
            _ => format!("{first} *"),
        };
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer(value: Value) -> PermissionLayer {
        let (layer, problems) = PermissionLayer::parse(&value);
        assert!(problems.is_empty(), "{problems:?}");
        layer
    }

    fn policy(values: PermissionValues, trusted: bool) -> Policy {
        Policy {
            values,
            roots: vec![(PathBuf::from("/w/api"), trusted)],
            workdir: PathBuf::from("/w/api"),
            workdir_trusted: trusted,
            guarded: Vec::new(),
        }
    }

    fn command(line: &str) -> Call {
        Call {
            kind: PermissionKind::Command,
            command: Some(line.to_owned()),
            paths: Vec::new(),
        }
    }

    #[test]
    fn deny_all_refuses_every_kind_of_request() {
        let p = Policy::deny_all();
        for kind in [
            PermissionKind::Read,
            PermissionKind::Edit,
            PermissionKind::Command,
            PermissionKind::Fetch,
            PermissionKind::Other,
            PermissionKind::Plan,
        ] {
            assert!(denied(&p.decide(&call(kind, "src/a.rs"))), "{kind:?}");
        }
        assert!(denied(&p.decide(&command("ls"))));
    }

    fn call(kind: PermissionKind, path: &str) -> Call {
        Call {
            kind,
            command: None,
            paths: vec![PathBuf::from(path)],
        }
    }

    fn values(v: Value) -> PermissionValues {
        PermissionValues::combine(&[(LayerSource::User, layer(v))], None)
    }

    fn allowed(d: &Decision) -> bool {
        matches!(d, Decision::Allow { .. })
    }

    fn denied(d: &Decision) -> bool {
        matches!(d, Decision::Deny { .. })
    }

    #[test]
    fn a_full_layer_reads_back() {
        let l = layer(json!({
            "mode": "accept_edits", "read": "allow", "edit": "ask", "run_command": "deny",
            "network": "ask", "outside_workspace": "deny", "git_push": "allow",
            "rules": [{ "kind": "deny", "pattern": " rm -rf * " },
                      { "kind": "allow", "pattern": "cargo test *", "folder": "/w/api" }]
        }));
        assert_eq!(l.mode, Some(Mode::AcceptEdits));
        assert_eq!(l.actions[Action::RunCommand.index()], Some(Level::Deny));
        assert_eq!(l.actions[Action::GitPush.index()], Some(Level::Allow));
        assert_eq!(l.rules[0].pattern, "rm -rf *");
        assert_eq!(l.rules[1].folder.as_deref(), Some(Path::new("/w/api")));
        assert_eq!(PermissionLayer::parse(&json!({})), Default::default());
    }

    #[test]
    fn invalid_values_ask_and_invalid_rules_are_left_out() {
        let (l, problems) = PermissionLayer::parse(&json!({
            "edit": "maybe", "mode": 3,
            "rules": [{ "kind": "allow" }, { "kind": "deny", "pattern": "  " },
                      { "kind": "deny", "pattern": "rm *" }]
        }));
        assert_eq!(l.actions[Action::Edit.index()], Some(Level::Ask));
        assert_eq!(l.mode, Some(Mode::Ask));
        assert_eq!(l.rules.len(), 1);
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert!(problems[0].starts_with("permissions.mode"));
    }

    #[test]
    fn the_defaults_with_no_layers() {
        let v = PermissionValues::combine(&[], None);
        assert_eq!(v.mode, Mode::Ask);
        assert_eq!(v.level(Action::Read), Level::Allow);
        assert_eq!(v.level(Action::Edit), Level::Ask);
        assert_eq!(v.level(Action::OutsideWorkspace), Level::Deny);
        let p = Policy::default();
        assert_eq!(p.values.level(Action::Read), Level::Ask);
        assert_eq!(p.decide(&call(PermissionKind::Read, "a.rs")), Decision::Ask);
        assert_eq!(p.decide(&command("ls")), Decision::Ask);
    }

    #[test]
    fn the_workspace_and_an_untrusted_folder_only_tighten() {
        let user = (LayerSource::User, layer(json!({ "edit": "allow" })));
        let ws = |v| (LayerSource::Workspace, layer(v));
        let loose = PermissionValues::combine(
            &[
                (LayerSource::User, PermissionLayer::default()),
                ws(json!({ "edit": "allow", "mode": "auto" })),
            ],
            None,
        );
        assert_eq!(loose.level(Action::Edit), Level::Ask);
        assert_eq!(loose.mode, Mode::Ask);
        let tight = PermissionValues::combine(&[user.clone(), ws(json!({ "edit": "deny" }))], None);
        assert_eq!(tight.level(Action::Edit), Level::Deny);

        let folder = |trusted| {
            (
                LayerSource::Folder { trusted },
                layer(json!({ "mode": "auto", "network": "allow" })),
            )
        };
        let untrusted = PermissionValues::combine(&[folder(false)], None);
        assert_eq!(untrusted.mode, Mode::Ask);
        assert_eq!(untrusted.level(Action::Network), Level::Ask);
        let trusted = PermissionValues::combine(&[folder(true)], None);
        assert_eq!(trusted.mode, Mode::Auto);
        assert_eq!(trusted.level(Action::Network), Level::Allow);
    }

    #[test]
    fn allow_rules_come_only_from_layers_that_may_loosen() {
        let rules = json!({ "rules": [{ "kind": "allow", "pattern": "make *" },
                                       { "kind": "deny", "pattern": "rm *" }] });
        let v = PermissionValues::combine(&[(LayerSource::Workspace, layer(rules.clone()))], None);
        assert!(v.allow.is_empty());
        assert_eq!(v.deny, ["rm *"]);
        let v = PermissionValues::combine(
            &[(LayerSource::Folder { trusted: true }, layer(rules))],
            None,
        );
        assert_eq!(v.allow, ["make *"]);
    }

    #[test]
    fn a_pinned_user_rule_applies_only_to_its_folder() {
        let l = layer(
            json!({ "rules": [{ "kind": "allow", "pattern": "npm run *", "folder": "/w/api" }] }),
        );
        let at = |f: &str| {
            PermissionValues::combine(&[(LayerSource::User, l.clone())], Some(Path::new(f)))
        };
        assert_eq!(at("/w/api").allow, ["npm run *"]);
        assert!(at("/w/web").allow.is_empty());
        assert!(
            PermissionValues::combine(&[(LayerSource::User, l)], None)
                .allow
                .is_empty()
        );
    }

    #[test]
    fn patterns_match_whole_commands() {
        assert!(matches("cargo test *", "cargo test"));
        assert!(matches("cargo test *", "cargo  test --release"));
        assert!(!matches("cargo test *", "cargo testing"));
        assert!(!matches("cargo test", "cargo test --release"));
        assert!(matches("*", "anything at all"));
        assert!(matches("npm run * --fix", "npm run lint --fix"));
        assert!(!matches("npm run * --fix", "npm run lint"));
    }

    #[test]
    fn lines_split_into_commands_outside_quotes() {
        let s = split_command("cargo test && rm -rf ~");
        assert_eq!(s.commands, ["cargo test", "rm -rf ~"]);
        assert!(!s.opaque);
        assert_eq!(
            split_command("echo \"a && b\"").commands,
            ["echo \"a && b\""]
        );
        assert_eq!(split_command("echo 'a; b'").commands, ["echo 'a; b'"]);
        assert_eq!(
            split_command("a | b || c; d & e\nf").commands,
            ["a", "b", "c", "d", "e", "f"]
        );
        assert_eq!(split_command("echo a\\;b").commands, ["echo a\\;b"]);
    }

    #[test]
    fn substitutions_and_subshells_make_a_line_opaque() {
        let s = split_command("echo $(rm -rf x)");
        assert!(s.opaque);
        assert_eq!(s.inner, ["rm -rf x"]);
        let s = split_command("echo \"`whoami`\"");
        assert!(s.opaque);
        assert_eq!(s.inner, ["whoami"]);
        let s = split_command("(cd x && make)");
        assert!(s.opaque);
        assert_eq!(s.inner, ["cd x", "make"]);
        assert!(split_command("diff <(ls a) b").opaque);
        assert!(!split_command("echo '$(no)'").opaque);
    }

    #[test]
    fn always_rules_take_the_command_prefix() {
        assert_eq!(always_rules("cargo test --release"), ["cargo test *"]);
        assert_eq!(always_rules("ls -la"), ["ls *"]);
        assert_eq!(always_rules("./run.sh"), ["./run.sh *"]);
        assert_eq!(always_rules("cat src/a.rs"), ["cat *"]);
        assert_eq!(always_rules("npm run lint && npm run test"), ["npm run *"]);
        assert!(always_rules("echo $(date)").is_empty());
    }

    #[test]
    fn a_deny_rule_wins_over_an_allow_action() {
        let p = policy(
            values(json!({ "run_command": "allow", "mode": "auto",
                           "rules": [{ "kind": "deny", "pattern": "rm -rf *" }] })),
            true,
        );
        assert_eq!(
            p.decide(&command("rm -rf build")),
            Decision::Deny {
                reason: "Refused by rule `rm -rf *`".into()
            }
        );
        assert!(denied(&p.decide(&command("echo $(rm -rf x)"))));
        assert!(allowed(&p.decide(&command("ls"))));
    }

    #[test]
    fn an_allow_rule_wins_over_ask_even_in_mode_ask() {
        let p = policy(
            values(json!({ "rules": [{ "kind": "allow", "pattern": "cargo test *" }] })),
            true,
        );
        assert_eq!(
            p.decide(&command("cargo test -p x")),
            Decision::Allow {
                reason: "Allowed by rule `cargo test *`".into()
            }
        );
        assert_eq!(p.decide(&command("cargo build")), Decision::Ask);
    }

    #[test]
    fn a_line_is_allowed_only_when_every_command_is() {
        let p = policy(
            values(
                json!({ "rules": [{ "kind": "allow", "pattern": "cargo test *" },
                                     { "kind": "allow", "pattern": "echo *" }] }),
            ),
            true,
        );
        assert_eq!(p.decide(&command("cargo test && rm -rf ~")), Decision::Ask);
        assert!(allowed(&p.decide(&command("cargo test && echo done"))));
        assert_eq!(p.decide(&command("echo $(cargo test)")), Decision::Ask);
        let deny = policy(
            values(
                json!({ "rules": [{ "kind": "allow", "pattern": "cargo test *" },
                                     { "kind": "deny", "pattern": "rm -rf *" }] }),
            ),
            true,
        );
        assert!(denied(&deny.decide(&command("cargo test && rm -rf ~"))));
    }

    #[test]
    fn each_mode_against_edits_and_commands() {
        let edit = call(PermissionKind::Edit, "src/a.rs");
        let at = |mode: &str, edit_level: &str| {
            policy(
                values(json!({ "mode": mode, "edit": edit_level, "run_command": "allow" })),
                true,
            )
        };
        assert_eq!(at("ask", "allow").decide(&edit), Decision::Ask);
        assert_eq!(at("ask", "allow").decide(&command("ls")), Decision::Ask);
        assert!(allowed(&at("accept_edits", "ask").decide(&edit)));
        assert!(allowed(&at("accept_edits", "ask").decide(&command("ls"))));
        assert!(denied(&at("accept_edits", "deny").decide(&edit)));
        assert!(allowed(&at("auto", "ask").decide(&edit)));
        assert!(denied(&at("auto", "deny").decide(&edit)));
        let ask_commands = policy(values(json!({ "mode": "accept_edits" })), true);
        assert_eq!(ask_commands.decide(&command("ls")), Decision::Ask);
    }

    #[test]
    fn a_restricted_folder_refuses_edits_and_commands_even_in_auto() {
        let p = policy(values(json!({ "mode": "auto" })), false);
        let restricted = Decision::Deny {
            reason: "api is restricted. Trust it in Settings › Permissions".into(),
        };
        assert_eq!(p.decide(&call(PermissionKind::Edit, "a.rs")), restricted);
        assert_eq!(p.decide(&command("ls")), restricted);
        assert!(allowed(&p.decide(&call(PermissionKind::Read, "a.rs"))));
    }

    /// `091` FR-011: in every mode, after Deny and a restricted folder.
    #[test]
    fn an_edit_of_what_a_folder_brings_asks() {
        let rules = json!([{ "kind": "allow", "pattern": "*" }]);
        for mode in ["ask", "accept_edits", "auto"] {
            let values = values(json!({ "mode": mode, "edit": "allow", "rules": rules }));
            let mut p = policy(values, true);
            p.guarded = vec!["/w/api/tools/run.js".into()];
            for path in [
                ".claude/settings.json",
                ".claude/settings.local.json",
                ".claude/skills/a/SKILL.md",
                "src/../.Claude/Settings.json",
                "app/.mcp.json",
                ".codex/hooks.json",
                ".agents/skills/a/agents/openai.yaml",
                ".coris/settings.json",
                "tools/run.js",
                ".claude/worktrees/x/.claude/settings.json",
            ] {
                assert_eq!(p.decide(&call(PermissionKind::Edit, path)), Decision::Ask);
            }
            for path in [
                "src/a.rs",
                ".claude/worktrees/x/src/a.rs",
                ".claude/rules/a.md",
                "CLAUDE.md",
            ] {
                let decision = p.decide(&call(PermissionKind::Edit, path));
                assert_eq!(allowed(&decision), mode != "ask", "{mode} {path}");
            }
            assert!(allowed(&p.decide(&call(PermissionKind::Read, ".mcp.json"))));
        }
        let hook = call(PermissionKind::Edit, ".claude/settings.json");
        let no = policy(values(json!({ "mode": "auto", "edit": "deny" })), true);
        assert!(denied(&no.decide(&hook)));
        let restricted = policy(values(json!({ "mode": "auto" })), false);
        assert!(denied(&restricted.decide(&hook)));
        // A worktree under `.claude` is a folder like any other.
        let mut tree = policy(values(json!({ "mode": "auto" })), true);
        tree.workdir = "/w/api/.claude/skills/x".into();
        assert!(allowed(
            &tree.decide(&call(PermissionKind::Edit, "src/a.rs"))
        ));
    }

    #[test]
    fn an_edit_in_a_restricted_second_root_is_refused() {
        let mut p = policy(values(json!({ "mode": "auto" })), true);
        p.roots.push((PathBuf::from("/w/web"), false));
        let d = p.decide(&call(PermissionKind::Edit, "/w/web/index.html"));
        assert_eq!(
            d,
            Decision::Deny {
                reason: "web is restricted. Trust it in Settings › Permissions".into()
            }
        );
        assert!(allowed(
            &p.decide(&call(PermissionKind::Edit, "/w/api/x.rs"))
        ));
    }

    #[test]
    fn outside_the_workspace_and_push_add_their_actions() {
        let p = policy(values(json!({ "mode": "auto" })), true);
        assert!(denied(
            &p.decide(&call(PermissionKind::Read, "/etc/passwd"))
        ));
        assert!(denied(
            &p.decide(&call(PermissionKind::Read, "../../etc/passwd"))
        ));
        assert!(allowed(
            &p.decide(&call(PermissionKind::Read, "src/../a.rs"))
        ));
        let push = policy(
            values(json!({ "run_command": "allow", "git_push": "deny" })),
            true,
        );
        assert!(denied(
            &push.decide(&command("git fetch && git  push origin"))
        ));
        let p = policy(
            values(
                json!({ "git_push": "ask", "rules": [{ "kind": "allow", "pattern": "git push *" }] }),
            ),
            true,
        );
        assert!(allowed(&p.decide(&command("git push"))));
    }

    #[test]
    fn an_added_folder_is_inside_and_only_makes_stricter() {
        let edit = |path: &str| call(PermissionKind::Edit, path);
        let mut policy = policy(
            values(json!({ "mode": "accept_edits", "outside_workspace": "deny" })),
            true,
        );
        assert!(denied(&policy.decide(&edit("/w/web/a.ts"))));
        policy.add_folder(
            "/w/web".into(),
            &layer(json!({ "mode": "auto", "network": "allow",
                "rules": [{ "kind": "allow", "pattern": "npm *" },
                          { "kind": "deny", "pattern": "rm *" }] })),
        );
        assert!(allowed(&policy.decide(&edit("/w/web/a.ts"))));
        assert!(denied(&policy.decide(&edit("/w/docs/a.md"))));
        // What it allows more does not count, what it refuses does.
        assert_eq!(policy.values.mode, Mode::AcceptEdits);
        assert_eq!(policy.values.level(Action::Network), Level::Ask);
        assert_eq!(policy.decide(&command("npm test")), Decision::Ask);
        assert!(denied(&policy.decide(&command("rm -r x"))));
        policy.add_folder("/w/docs".into(), &layer(json!({ "edit": "deny" })));
        assert!(denied(&policy.decide(&edit("src/a.rs"))));
    }

    #[test]
    fn other_tools_always_ask_and_fetch_is_the_network() {
        let p = policy(values(json!({ "mode": "auto" })), true);
        let other = Call {
            kind: PermissionKind::Other,
            command: None,
            paths: Vec::new(),
        };
        assert_eq!(p.decide(&other), Decision::Ask);
        // No setting approves a plan (`069` FR-002).
        let plan = Call {
            kind: PermissionKind::Plan,
            ..other.clone()
        };
        assert_eq!(p.decide(&plan), Decision::Ask);
        let fetch = Call {
            kind: PermissionKind::Fetch,
            command: None,
            paths: Vec::new(),
        };
        assert!(allowed(&p.decide(&fetch)));
        let deny = policy(values(json!({ "mode": "auto", "network": "deny" })), true);
        assert!(denied(&deny.decide(&fetch)));
    }

    #[test]
    fn resolve_path_names_new_files_by_their_canonical_parent() {
        let dir = tempfile::tempdir().unwrap();
        let canonical = dir.path().canonicalize().unwrap();
        assert_eq!(
            resolve_path(dir.path(), Path::new("new.rs")),
            canonical.join("new.rs")
        );
        assert_eq!(resolve_path(dir.path(), Path::new(".")), canonical);
    }

    /// `089` FR-007, SC-003, `090` FR-003: what reaches another session's
    /// agent or starts one always asks, the rest follows its setting, the
    /// folder and the mode.
    #[test]
    fn between_sessions_three_actions_cannot_be_allowed() {
        let sessions = json!({
            "session_read": "allow", "session_message": "allow",
            "session_rename": "deny", "session_archive": "allow",
            "session_split": "allow",
        });
        let (l, problems) = PermissionLayer::parse(&sessions);
        assert_eq!(
            problems,
            [
                "permissions.session_message: cannot be allowed",
                "permissions.session_archive: cannot be allowed",
                "permissions.session_split: cannot be allowed",
            ]
        );
        assert_eq!(l.actions[Action::SessionMessage.index()], Some(Level::Ask));
        for mode in Mode::ALL {
            let v = values(json!({ "mode": mode.key() }));
            for action in [Action::SessionRead, Action::SessionRename] {
                let level = if mode == Mode::Auto {
                    Level::Allow
                } else {
                    Level::Ask
                };
                assert_eq!(v.for_sessions(action), level, "{mode:?} {action:?}");
            }
            for action in [
                Action::SessionMessage,
                Action::SessionArchive,
                Action::SessionSplit,
            ] {
                assert!(action.never_allow());
                assert_eq!(v.for_sessions(action), Level::Ask, "{mode:?} {action:?}");
            }
            let v = values(
                json!({ "mode": mode.key(), "session_read": "allow", "session_archive": "deny" }),
            );
            assert_eq!(v.for_sessions(Action::SessionRead), Level::Allow);
            assert_eq!(v.for_sessions(Action::SessionArchive), Level::Deny);
        }
        for settings in Mode::ALL {
            for part in Mode::ALL {
                let v = values(json!({ "mode": settings.key() })).at_most(Some(part));
                assert!(!v.mode.looser_than(settings) && !v.mode.looser_than(part));
                assert!(v.mode == settings || v.mode == part);
            }
        }
        assert_eq!(
            values(json!({ "mode": "auto" })).at_most(None).mode,
            Mode::Auto
        );
        // A folder only tightens, as with the other actions.
        let layers = [
            (LayerSource::User, layer(json!({ "session_rename": "ask" }))),
            (
                LayerSource::Workspace,
                layer(json!({ "session_rename": "allow", "session_read": "deny" })),
            ),
        ];
        let v = PermissionValues::combine(&layers, None);
        assert_eq!(v.for_sessions(Action::SessionRename), Level::Ask);
        assert_eq!(v.for_sessions(Action::SessionRead), Level::Deny);
    }
}
