//! What the folder's `.coris/settings.json` lets agents do more (`015`
//! FR-014): a mode, actions and rules. What only forbids is left out.

use std::path::Path;

use serde_json::Value;

use super::{Agent, Kind, Reader};

pub(super) fn read(reader: &mut Reader, folder: &Path) {
    let path = folder.join(".coris/settings.json");
    let Some(source) = reader.file(Agent::Coris, &path) else {
        return;
    };
    // With comments, as Coris reads its settings.
    let options = jsonc_parser::ParseOptions::default();
    let Ok(settings) = jsonc_parser::parse_to_serde_value::<Value>(&source.text, &options) else {
        // Coris takes nothing from it either.
        return;
    };
    let Some(permissions) = settings["permissions"].as_object() else {
        return;
    };
    for (key, value) in permissions {
        let name = format!("permissions.{key}");
        match key.as_str() {
            "mode" if value == "ask" => {}
            "rules" => {
                let allows = |rule: &&Value| rule["kind"] != "deny";
                let rules = value.as_array().into_iter().flatten().filter(allows);
                let patterns = rules.map(|r| r.get("pattern").unwrap_or(r).clone());
                reader.rules(&source, &name, &patterns.collect());
            }
            // "Ask" is more than the user's own "Deny".
            _ if value == "deny" => {}
            _ => reader.setting(&source, Kind::Allows, &name, value),
        }
    }
}
