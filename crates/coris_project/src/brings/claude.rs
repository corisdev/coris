//! What Claude Code reads from a folder (research R2 to R4).

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use saphyr::{LoadableYamlNode as _, Scalar, Yaml};
use serde_json::{Map, Value};

use super::mark::Hash;
use super::{Agent, Found, Kind, Reader, Source, show};

const AGENT: Agent = Agent::Claude;

/// Keys that change looks, the model or the text the agent gets, and nothing
/// that runs. Any key that is not here counts (research R3).
const HARMLESS: &[&str] = &[
    "$schema",
    "advisorModel",
    "agent",
    "agentPushNotifEnabled",
    "alwaysThinkingEnabled",
    "attribution",
    "autoCompactEnabled",
    "autoConnectIde",
    "autoMemoryEnabled",
    "autoScrollEnabled",
    "autoUpdatesChannel",
    "availableModels",
    "awaySummaryEnabled",
    "axScreenReader",
    "claudeMdExcludes",
    "companyAnnouncements",
    "diffTool",
    "editorMode",
    "effortLevel",
    "emojiCompletionEnabled",
    "enforceAvailableModels",
    "externalEditorContext",
    "fallbackModel",
    "fastMode",
    "fastModePerSessionOptIn",
    "feedbackSurveyRate",
    "footerLinksRegexes",
    "includeCoAuthoredBy",
    "includeGitInstructions",
    "inputNeededNotifEnabled",
    "language",
    "minimumVersion",
    "model",
    "outputStyle",
    "permissionExplainerEnabled",
    "prUrlTemplate",
    "preferredNotifChannel",
    "prefersReducedMotion",
    "respectGitignore",
    "showClearContextOnPlanAccept",
    "showThinkingSummaries",
    "showTurnDuration",
    "skillListingBudgetFraction",
    "skillListingMaxDescChars",
    "skillOverrides",
    "skippedMarketplaces",
    "skippedPlugins",
    "spinnerTipsEnabled",
    "spinnerTipsOverride",
    "spinnerVerbs",
    "syntaxHighlightingDisabled",
    "teammateDefaultModel",
    "teammateMode",
    "terminalProgressBarEnabled",
    "theme",
    "tui",
    "verbose",
    "viewMode",
    "vimInsertModeRemaps",
    "voice",
    "voiceEnabled",
    "wheelScrollAccelerationEnabled",
    "workflowKeywordTriggerEnabled",
    "workflowSizeGuideline",
];

/// Keys that only forbid. Set to `false` they could take back what the user
/// forbids, so then they count.
const STRICTER: &[&str] = &[
    "blockedMarketplaces",
    "deniedMcpServers",
    "disableAgentView",
    "disableAllHooks",
    "disableArtifact",
    "disableAutoMode",
    "disableBrowserExternalNavigation",
    "disableBundledSkills",
    "disableClaudeAiConnectors",
    "disableDeepLinkRegistration",
    "disableMobileSimulatorTools",
    "disableRemoteControl",
    "disableSideloadFlags",
    "disableSkillShellExecution",
    "disableWorkflows",
    "disabledMcpjsonServers",
    "permissions.ask",
    "permissions.blockWritesOutsideWorkingDirectories",
    "permissions.deny",
    "permissions.disableAutoMode",
    "permissions.disableBypassPermissionsMode",
    "requiredMinimumVersion",
    "sandbox.credentials.envVars",
    "sandbox.credentials.files",
    "sandbox.failIfUnavailable",
    "sandbox.filesystem.denyRead",
    "sandbox.filesystem.denyWrite",
    "sandbox.network.deniedDomains",
    "sandbox.network.strictAllowlist",
    "strictPluginOnlyCustomization",
];

/// Keys that let the agent do more, rather than start something.
const ALLOWS: &[&str] = &[
    "allowedHttpHookUrls",
    "allowedMcpServers",
    "askUserQuestionTimeout",
    "autoMode",
    "enableAllProjectMcpServers",
    "enabledMcpjsonServers",
    "httpHookAllowedEnvVars",
    "skipDangerousModePermissionPrompt",
    "skipWebFetchPreflight",
    "useAutoModeDuringPlan",
];

/// The parts of front matter that run or allow (research R4), as [`squash`]
/// writes them.
const HOOKS: &str = "hooks";
const TOOLS: &str = "allowedtools";
const SERVERS: &str = "mcpservers";
const MODE: &str = "permissionmode";

pub(super) fn read(reader: &mut Reader, below: &[PathBuf], home: Option<&Path>) {
    let checkout = reader.checkout.clone();
    settings(reader, &checkout.dir.join(".claude/settings.json"));
    let mut local = vec![&checkout.dir, &checkout.root, &checkout.main];
    dedup(&mut local);
    for dir in local {
        settings(reader, &dir.join(".claude/settings.local.json"));
    }
    // Claude Code looks for this one in every folder above, also outside of
    // the checkout.
    for dir in checkout.dir.ancestors() {
        servers(reader, &dir.join(".mcp.json"));
    }
    // Without git it goes on upwards; the user's own folder is not the
    // project's.
    let up = match checkout.git {
        true => checkout.up(),
        false => {
            let own = |d: &&Path| home.is_none_or(|home| !home.starts_with(d));
            let up = checkout.dir.ancestors().take_while(own);
            up.map(Path::to_path_buf).collect()
        }
    };
    for (kind, read) in [
        ("skills", skills as fn(&mut Reader, &Path)),
        ("commands", commands),
        ("agents", subagents),
    ] {
        let own = up.iter().map(|d| d.join(".claude").join(kind));
        let mut dirs: Vec<PathBuf> = own.filter(|d| d.exists()).collect();
        if dirs.is_empty() {
            dirs.push(checkout.main.join(".claude").join(kind));
        }
        if kind == "skills" {
            dirs.extend(below.iter().map(|d| d.join(".claude/skills")));
        }
        dirs.sort();
        dirs.dedup();
        for dir in dirs {
            read(reader, &dir);
        }
    }
    for dir in checkout.up() {
        for name in ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"] {
            reader.instructions(AGENT, &dir.join(name));
        }
    }
    for dir in ["rules", "output-styles"] {
        let dir = checkout.dir.join(".claude").join(dir);
        for file in reader.files_in(AGENT, &dir, ".md") {
            reader.instructions(AGENT, &file);
        }
    }
}

fn dedup(dirs: &mut Vec<&PathBuf>) {
    let mut seen = Vec::new();
    dirs.retain(|dir| {
        let new = !seen.contains(dir);
        seen.push(*dir);
        new
    });
}

fn settings(reader: &mut Reader, path: &Path) {
    let Some((source, settings)) = reader.json(AGENT, path) else {
        return;
    };
    for (key, value) in &settings {
        match key.as_str() {
            "hooks" => reader.hooks(&source, "", value),
            "permissions" => permissions(reader, &source, value),
            "sandbox" => sandbox(reader, &source, key, value),
            // A plugin that is turned off does not run.
            "enabledPlugins" => {
                let mut on = value.clone();
                if let Value::Object(plugins) = &mut on {
                    plugins.retain(|_, on| *on != false);
                }
                reader.settings(&source, Kind::Program, key, &on);
            }
            "env" | "extraKnownMarketplaces" | "pluginConfigs" => {
                reader.settings(&source, Kind::Program, key, value);
            }
            "enabledMcpjsonServers" => reader.rules(&source, key, value),
            "statusLine" | "subagentStatusLine" | "fileSuggestion" => {
                let found = Found {
                    kind: Kind::Program,
                    name: key,
                    text: &show::command(value),
                    ident: key,
                    value,
                    at: &[key],
                };
                reader.add(&source, found);
            }
            _ if harmless(key, value) => {}
            _ if ALLOWS.contains(&&**key) => reader.setting(&source, Kind::Allows, key, value),
            _ => reader.setting(&source, Kind::Program, key, value),
        }
    }
}

fn harmless(key: &str, value: &Value) -> bool {
    HARMLESS.contains(&key) || (STRICTER.contains(&key) && *value != false)
}

fn permissions(reader: &mut Reader, source: &Source, value: &Value) {
    let Value::Object(permissions) = value else {
        return reader.setting(source, Kind::Allows, "permissions", value);
    };
    for (key, value) in permissions {
        let name = format!("permissions.{key}");
        let asks = ["default", "manual", "plan"].iter().any(|m| value == m);
        match key.as_str() {
            "allow" | "additionalDirectories" => reader.rules(source, &name, value),
            "defaultMode" if asks => {}
            _ if harmless(&name, value) => {}
            _ => reader.setting(source, Kind::Allows, &name, value),
        }
    }
}

/// Each setting of the sandbox under its whole name.
fn sandbox(reader: &mut Reader, source: &Source, name: &str, value: &Value) {
    match value {
        _ if harmless(name, value) => {}
        Value::Object(settings) if name.matches('.').count() < 2 => {
            for (key, value) in settings {
                sandbox(reader, source, &format!("{name}.{key}"), value);
            }
        }
        _ => reader.setting(source, Kind::Allows, name, value),
    }
}

fn servers(reader: &mut Reader, path: &Path) {
    let Some((source, file)) = reader.json(AGENT, path) else {
        return;
    };
    for (key, value) in &file {
        match key.as_str() {
            "mcpServers" => reader.servers(&source, "", value),
            "$schema" => {}
            _ => reader.setting(&source, Kind::Program, key, value),
        }
    }
}

fn skills(reader: &mut Reader, dir: &Path) {
    for name in reader.names(AGENT, dir) {
        let skill = dir.join(&name);
        let manifest = skill.join(".claude-plugin");
        if manifest.exists() {
            plugin(reader, &skill, &name);
        }
        if let Some(source) = reader.file(AGENT, &skill.join("SKILL.md")) {
            text(reader, &source, "skill", &name);
        }
    }
}

/// A plugin in the folder of the skills brings hooks, servers and commands of
/// its own. It is one entry, which changes with any of its files.
fn plugin(reader: &mut Reader, dir: &Path, name: &str) {
    let files = reader.files_in(AGENT, dir, "");
    let value = reader.folder_mark(&files);
    let path = dir.join(".claude-plugin/plugin.json");
    let source = Source {
        agent: AGENT,
        place: reader.place(&path),
        path,
        text: String::new(),
    };
    let found = Found {
        kind: Kind::Program,
        name: &format!("plugin {name}"),
        text: "May bring hooks, servers and commands of its own",
        ident: "plugin",
        value: &value,
        at: &[],
    };
    reader.add(&source, found);
}

fn commands(reader: &mut Reader, dir: &Path) {
    markdown(reader, dir, "command");
}

fn subagents(reader: &mut Reader, dir: &Path) {
    markdown(reader, dir, "subagent");
}

fn markdown(reader: &mut Reader, dir: &Path, what: &str) {
    for file in reader.files_in(AGENT, dir, ".md") {
        let name = file.strip_prefix(dir).unwrap_or(&file).with_extension("");
        if let Some(source) = reader.file(AGENT, &file) {
            text(reader, &source, what, &name.to_string_lossy());
        }
    }
}

/// A skill, a command or a subagent: its text is read only, and what its
/// front matter allows and the commands in it run.
fn text(reader: &mut Reader, source: &Source, what: &str, name: &str) {
    let of = format!("{what} {name}");
    let (front, body) = split(&source.text);
    let front = match front.map(front_matter) {
        None => Map::new(),
        Some(Some(front)) => front,
        Some(None) => {
            // Claude Code makes do with one that is not proper YAML, as many
            // are. It matters only when it holds something that runs.
            let keys = front.unwrap_or_default().lines();
            let mut keys = keys
                .filter_map(|l| l.split_once(':'))
                .map(|(k, _)| squash(k));
            if keys.any(|k| [HOOKS, TOOLS, SERVERS, MODE].contains(&&*k)) {
                reader.broken(source);
            }
            Map::new()
        }
    };
    let description = front.get("description").and_then(Value::as_str);
    let found = Found {
        kind: Kind::Skill,
        name: &of,
        text: description.unwrap_or_default(),
        ident: "",
        value: &Value::String(Hash::of(source.text.as_bytes())),
        at: &[],
    };
    reader.add(source, found);
    let inner = format!("{of}: ");
    for (key, value) in &front {
        match squash(key).as_str() {
            HOOKS => reader.hooks(source, &inner, value),
            SERVERS => match value {
                Value::Array(servers) => {
                    for server in servers {
                        match server {
                            // By name: one that is listed where it is set up.
                            Value::String(_) => {}
                            server => reader.servers(source, &inner, server),
                        }
                    }
                }
                servers => reader.servers(source, &inner, servers),
            },
            TOOLS if value.is_null() => {}
            MODE if value == "default" || value == "plan" => {}
            TOOLS | MODE => {
                reader.setting(source, Kind::Allows, &format!("{inner}{key}"), value);
            }
            _ => {}
        }
    }
    for command in commands_in(body) {
        let found = Found {
            kind: Kind::Program,
            name: &of,
            text: command,
            ident: "command",
            value: &Value::String(command.to_owned()),
            at: &[command],
        };
        reader.add(source, found);
    }
}

/// `allowed-tools` and `allowedTools` alike.
fn squash(key: &str) -> String {
    let key = key.trim().trim_matches(['"', '\'']);
    key.to_ascii_lowercase().replace(['-', '_'], "")
}

/// The front matter and what follows it.
fn split(text: &str) -> (Option<&str>, &str) {
    static FRONT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)\A\s*---[ \t]*\r?\n(.*?)(?:\n|\A)---[ \t]*(?:\r?\n|\z)").expect("valid")
    });
    match FRONT.captures(text) {
        Some(found) => {
            let front = found.get(1).map(|m| m.as_str());
            let end = found.get(0).map_or(0, |m| m.end());
            (front, &text[end..])
        }
        None => (None, text),
    }
}

/// Front matter longer than this is not taken apart.
const MAX_FRONT: usize = 16 * 1024;
const MAX_NESTING: usize = 32;

fn front_matter(text: &str) -> Option<Map<String, Value>> {
    if text.len() > MAX_FRONT {
        return None;
    }
    let docs = Yaml::load_from_str(text).ok()?;
    match docs.first().map(|doc| json(doc, 0)) {
        None | Some(Some(Value::Null)) => Some(Map::new()),
        Some(Some(Value::Object(map))) => Some(map),
        Some(_) => None,
    }
}

fn json(yaml: &Yaml, depth: usize) -> Option<Value> {
    if depth > MAX_NESTING {
        return None;
    }
    Some(match yaml {
        Yaml::Value(Scalar::Null) => Value::Null,
        Yaml::Value(Scalar::Boolean(on)) => (*on).into(),
        Yaml::Value(Scalar::Integer(number)) => (*number).into(),
        Yaml::Value(Scalar::FloatingPoint(number)) => number.to_string().into(),
        Yaml::Value(Scalar::String(text)) => text.to_string().into(),
        Yaml::Sequence(items) => {
            let items = items.iter().map(|item| json(item, depth + 1));
            Value::Array(items.collect::<Option<_>>()?)
        }
        Yaml::Mapping(map) => {
            let mut object = Map::new();
            for (key, value) in map {
                let key = match json(key, depth + 1)? {
                    Value::String(key) => key,
                    other => other.to_string(),
                };
                object.insert(key, json(value, depth + 1)?);
            }
            Value::Object(object)
        }
        _ => return None,
    })
}

/// The commands Claude Code runs when it loads the text: `` !`…` `` at the
/// start of a line or after a space, and ```` ```! ```` blocks.
fn commands_in(text: &str) -> Vec<&str> {
    static INLINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^|\s)!`([^`]+)`").expect("valid"));
    static BLOCK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)```!(.*?)(?:```|\z)").expect("valid"));
    let inline = INLINE.captures_iter(text);
    let found = inline.chain(BLOCK.captures_iter(text));
    found
        .filter_map(|c| c.get(1))
        .map(|m| m.as_str().trim())
        .filter(|c| !c.is_empty())
        .collect()
}

#[cfg(test)]
pub(super) const LISTS: [&[&str]; 3] = [HARMLESS, STRICTER, ALLOWS];
