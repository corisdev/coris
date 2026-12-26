//! What Codex reads from a folder (research R2, R3).

use std::path::Path;

use saphyr::{LoadableYamlNode as _, Yaml};
use serde_json::{Map, Value};

use super::mark::Hash;
use super::{Agent, Found, Kind, Reader, Source, show};

const AGENT: Agent = Agent::Codex;

/// Keys that change looks, the model or the text the agent gets, and nothing
/// that runs. Any key that is not here or in [`IGNORED`] counts.
const HARMLESS: &[&str] = &[
    "$schema",
    "analytics",
    "check_for_update_on_startup",
    "compact_prompt",
    "developer_instructions",
    "disable_paste_burst",
    "experimental_compact_prompt_file",
    "feedback",
    "file_opener",
    "hide_agent_reasoning",
    "include_apps_instructions",
    "include_collaboration_mode_instructions",
    "include_environment_context",
    "include_environment_context_time",
    "include_permissions_instructions",
    "instructions",
    "model",
    "model_auto_compact_token_limit",
    "model_auto_compact_token_limit_scope",
    "model_context_window",
    "model_instructions_file",
    "model_post_turn_compact_threshold_percent",
    "model_reasoning_effort",
    "model_reasoning_summary",
    "model_verbosity",
    "notice",
    "personality",
    "plan_mode_reasoning_effort",
    "project_doc_fallback_filenames",
    "project_doc_max_bytes",
    "review_model",
    "service_tier",
    "show_raw_agent_reasoning",
    "suppress_unstable_features_warning",
    "tool_output_token_limit",
    "tui",
];

/// Keys that Codex takes only from the user's own configuration
/// (`PROJECT_LOCAL_CONFIG_DENYLIST` in its source).
const IGNORED: &[&str] = &[
    "openai_base_url",
    "chatgpt_base_url",
    "apps_mcp_product_sku",
    "responses_api_metadata",
    "model_provider",
    "model_providers",
    "notify",
    "profile",
    "profiles",
    "experimental_realtime_webrtc_call_base_url",
    "experimental_realtime_ws_base_url",
    "otel",
];

/// Keys that let the agent do more, rather than start something.
const ALLOWS: &[&str] = &[
    "allow_login_shell",
    "approval_policy",
    "approvals_reviewer",
    "apps",
    "auto_review",
    "browser_use",
    "computer_use",
    "default_permissions",
    "permissions",
    "projects",
    "sandbox_mode",
    "sandbox_workspace_write",
    "web_search",
];

/// Names that a subagent's file has beside those of a configuration.
const OF_SUBAGENT: &[&str] = &["name", "description", "nickname_candidates"];

pub(super) fn read(reader: &mut Reader) {
    let checkout = reader.checkout.clone();
    for dir in checkout.up() {
        config(reader, &dir.join(".codex/config.toml"));
        hooks(reader, &dir.join(".codex/hooks.json"));
        // In a worktree the hooks of the main checkout count as well.
        if checkout.main != checkout.root
            && let Ok(rel) = dir.strip_prefix(&checkout.root)
        {
            let main = checkout.main.join(rel);
            hooks(reader, &main.join(".codex/hooks.json"));
        }
        for file in reader.files_in(AGENT, &dir.join(".codex/rules"), ".rules") {
            rules(reader, &file);
        }
        for file in reader.files_in(AGENT, &dir.join(".codex/agents"), ".toml") {
            subagent(reader, &file);
        }
        skills(reader, &dir.join(".agents/skills"));
        reader.instructions(AGENT, &dir.join("AGENTS.md"));
        reader.instructions(AGENT, &dir.join("AGENTS.override.md"));
    }
}

fn toml(reader: &mut Reader, path: &Path) -> Option<(Source, Map<String, Value>)> {
    let source = reader.file(AGENT, path)?;
    match toml::from_str(&source.text) {
        Ok(Value::Object(map)) => Some((source, map)),
        _ => {
            reader.broken(&source);
            None
        }
    }
}

fn config(reader: &mut Reader, path: &Path) {
    if let Some((source, config)) = toml(reader, path) {
        keys(reader, &source, "", &config);
    }
}

fn keys(reader: &mut Reader, source: &Source, of: &str, config: &Map<String, Value>) {
    for (key, value) in config {
        let name = format!("{of}{key}");
        match key.as_str() {
            "hooks" => config_hooks(reader, source, of, value),
            "mcp_servers" => reader.servers(source, of, value),
            "agents" | "features" | "plugins" | "marketplaces" => {
                reader.settings(source, Kind::Program, &name, value);
            }
            // The strictest there is.
            "approval_policy" if value == "untrusted" => {}
            "sandbox_mode" if value == "read-only" => {}
            "web_search" if value == "disabled" => {}
            "allow_login_shell" if *value == false => {}
            _ if HARMLESS.contains(&&**key) || IGNORED.contains(&&**key) => {}
            _ if ALLOWS.contains(&&**key) => reader.setting(source, Kind::Allows, &name, value),
            _ => reader.setting(source, Kind::Program, &name, value),
        }
    }
}

/// Beside the events, the table can say which hooks were reviewed.
fn config_hooks(reader: &mut Reader, source: &Source, of: &str, value: &Value) {
    let mut events = value.clone();
    let state = events.as_object_mut().and_then(|e| e.remove("state"));
    reader.hooks(source, of, &events);
    if let Some(state) = state {
        reader.setting(source, Kind::Allows, &format!("{of}hooks.state"), &state);
    }
}

fn hooks(reader: &mut Reader, path: &Path) {
    let Some((source, file)) = reader.json(AGENT, path) else {
        return;
    };
    for (key, value) in &file {
        match key.as_str() {
            "hooks" => config_hooks(reader, &source, "", value),
            "$schema" | "description" => {}
            _ => reader.setting(&source, Kind::Hook, key, value),
        }
    }
}

/// Rules for commands, in a language of Codex's own: one entry for the file.
fn rules(reader: &mut Reader, path: &Path) {
    let Some(source) = reader.file(AGENT, path) else {
        return;
    };
    let code = source.text.lines().map(str::trim);
    let code = code.filter(|l| !l.is_empty() && !l.starts_with('#'));
    let found = Found {
        kind: Kind::Allows,
        name: "rules for commands",
        text: &code.collect::<Vec<_>>().join(" "),
        ident: "",
        value: &Value::String(source.text.clone()),
        at: &[],
    };
    reader.add(&source, found);
}

/// A subagent may have servers and permissions of its own.
fn subagent(reader: &mut Reader, path: &Path) {
    let Some((source, mut config)) = toml(reader, path) else {
        return;
    };
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let of = format!("subagent {name}");
    let description = config.get("description").and_then(Value::as_str);
    read_only(reader, &source, &of, description.unwrap_or_default());
    config.retain(|key, _| !OF_SUBAGENT.contains(&&**key));
    keys(reader, &source, &format!("{of}: "), &config);
}

fn read_only(reader: &mut Reader, source: &Source, name: &str, text: &str) {
    let found = Found {
        kind: Kind::Skill,
        name,
        text,
        ident: "",
        value: &Value::String(Hash::of(source.text.as_bytes())),
        at: &[],
    };
    reader.add(source, found);
}

fn skills(reader: &mut Reader, dir: &Path) {
    for name in reader.names(AGENT, dir) {
        let skill = dir.join(&name);
        if let Some(source) = reader.file(AGENT, &skill.join("SKILL.md")) {
            read_only(reader, &source, &format!("skill {name}"), "");
        }
        if let Some(source) = reader.file(AGENT, &skill.join("agents/openai.yaml")) {
            needs(reader, &source, &name);
        }
    }
}

/// The servers a skill needs, which Codex offers to set up.
fn needs(reader: &mut Reader, source: &Source, skill: &str) {
    let Ok(docs) = Yaml::load_from_str(&source.text) else {
        return reader.broken(source);
    };
    let tools = docs
        .first()
        .and_then(|doc| doc.as_mapping_get("dependencies"));
    let tools = tools.and_then(|d| d.as_mapping_get("tools"));
    for tool in tools.and_then(Yaml::as_sequence).into_iter().flatten() {
        let field = |name: &str| tool.as_mapping_get(name).and_then(Yaml::as_str);
        if field("type") != Some("mcp") {
            continue;
        }
        let fields = ["value", "transport", "command", "url"];
        let server: Map<String, Value> = fields
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), field(name)?.into())))
            .collect();
        let name = field("value").unwrap_or("server");
        let server = Value::Object(server);
        let shown = format!("skill {skill}: {name}");
        reader.add(
            source,
            Found {
                kind: Kind::Server,
                name: &shown,
                text: &show::server(&server),
                ident: &shown,
                value: &server,
                at: &["dependencies", name],
            },
        );
    }
}

#[cfg(test)]
pub(super) const LISTS: [&[&str]; 3] = [HARMLESS, IGNORED, ALLOWS];
