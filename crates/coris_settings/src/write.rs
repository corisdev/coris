//! Writing one value to one layer.

use std::path::{Path, PathBuf};

use crate::SettingsStore;
use crate::USER_ONLY;

/// The layer a value is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope<'a> {
    User,
    Workspace,
    /// The layer of the project with this root.
    Project(&'a Path),
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{key} can only be set in user settings")]
    UserOnly { key: String },
    #[error("the workspace has no file to save settings to")]
    NoWorkspaceFile,
    #[error("the project is not part of the workspace: {0}")]
    UnknownProject(PathBuf),
    #[error("{path}: {message}")]
    Invalid { path: PathBuf, message: String },
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub(crate) fn is_user_only(key: &str) -> bool {
    USER_ONLY
        .iter()
        .any(|k| key == *k || key.strip_prefix(k).is_some_and(|r| r.starts_with('.')))
}

impl SettingsStore {
    /// Sets `key` (dotted, for example `files.hide_ignored`) in one layer and
    /// returns the file written. Other keys, their order, the indentation
    /// and the comments of the file stay as they are; the file and its
    /// folder are created when missing. A file that does not parse, or one
    /// that is read-only, is left unchanged. The layer is re-read, so
    /// [`SettingsStore::resolve`] returns the new value.
    pub fn write(
        &mut self,
        scope: Scope<'_>,
        key: &str,
        value: serde_json::Value,
    ) -> Result<PathBuf, SettingsError> {
        self.edit(scope, key, Some(&value))
    }

    /// Removes `key` from one layer, so the next layer's value or the default
    /// applies again, and returns the file. The rest of the file is kept, as
    /// in [`SettingsStore::write`]; a missing key or file changes nothing.
    pub fn remove(&mut self, scope: Scope<'_>, key: &str) -> Result<PathBuf, SettingsError> {
        self.edit(scope, key, None)
    }

    /// Sets one of `root`'s language server switches in the user layer
    /// (`019`, `contracts/settings.md`): its master switch when `server` is
    /// `None`, else that server's switch for this folder. `lsp.folders` is
    /// written whole, because a folder's path cannot be a dotted key.
    pub fn write_lsp_switch(
        &mut self,
        root: &Path,
        server: Option<&str>,
        on: bool,
    ) -> Result<PathBuf, SettingsError> {
        let mut folders = match self.layer_value(Scope::User, "lsp.folders") {
            Some(serde_json::Value::Object(map)) => map.clone(),
            _ => serde_json::Map::new(),
        };
        let entry = folders
            .entry(crate::folder_key(root))
            .or_insert_with(|| serde_json::json!({}));
        if !entry.is_object() {
            *entry = serde_json::json!({});
        }
        let target = match server {
            None => entry,
            Some(name) => {
                let servers = entry
                    .as_object_mut()
                    .expect("an object")
                    .entry("servers")
                    .or_insert_with(|| serde_json::json!({}));
                if !servers.is_object() {
                    *servers = serde_json::json!({});
                }
                let one = servers
                    .as_object_mut()
                    .expect("an object")
                    .entry(name)
                    .or_insert_with(|| serde_json::json!({}));
                if !one.is_object() {
                    *one = serde_json::json!({});
                }
                one
            }
        };
        target
            .as_object_mut()
            .expect("an object")
            .insert("enabled".into(), on.into());
        self.write(Scope::User, "lsp.folders", folders.into())
    }

    /// Sets `key` to `value`, or removes it when `None`.
    fn edit(
        &mut self,
        scope: Scope<'_>,
        key: &str,
        value: Option<&serde_json::Value>,
    ) -> Result<PathBuf, SettingsError> {
        if scope != Scope::User && is_user_only(key) {
            return Err(SettingsError::UserOnly { key: key.into() });
        }
        let path = match scope {
            Scope::User => self.user.path.clone(),
            Scope::Workspace => self
                .workspace
                .as_ref()
                .ok_or(SettingsError::NoWorkspaceFile)?
                .path
                .clone(),
            Scope::Project(root) => self
                .projects
                .get(root)
                .ok_or_else(|| SettingsError::UnknownProject(root.to_path_buf()))?
                .path
                .clone(),
        };
        let existing = match std::fs::read_to_string(&path) {
            Ok(_) if is_read_only(&path) => {
                let source = std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "the file is read-only",
                );
                return Err(SettingsError::Io { path, source });
            }
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(SettingsError::Io { path, source });
            }
        };
        if value.is_none() && existing.is_none() {
            return Ok(path);
        }
        let text = if scope == Scope::Workspace {
            edit_json(&path, existing.as_deref(), key, value)?
        } else {
            edit_jsonc(&path, existing.as_deref(), key, value)?
        };
        if existing.as_deref() != Some(text.as_str()) {
            write_atomic(&path, &text)?;
        }
        self.reload(&path);
        self.last_written = Some(path.clone());
        Ok(path)
    }
}

fn invalid(path: &Path, message: impl ToString) -> SettingsError {
    SettingsError::Invalid {
        path: path.to_path_buf(),
        message: message.to_string(),
    }
}

fn is_read_only(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
}

/// Sets `key` in a user or project file through its syntax tree, so the rest
/// of the text, comments included, is kept.
fn edit_jsonc(
    path: &Path,
    existing: Option<&str>,
    key: &str,
    value: Option<&serde_json::Value>,
) -> Result<String, SettingsError> {
    use jsonc_parser::cst::CstRootNode;
    let text = existing.filter(|t| !t.trim().is_empty()).unwrap_or("{}\n");
    let root = CstRootNode::parse(text, &jsonc_parser::ParseOptions::default()).map_err(|e| {
        invalid(
            path,
            format!("{}:{}: {}", e.line_display(), e.column_display(), e.kind()),
        )
    })?;
    let mut object = root
        .object_value_or_create()
        .ok_or_else(|| invalid(path, "the file is not a JSON object"))?;
    let mut parts: Vec<&str> = key.split('.').collect();
    let leaf = parts.pop().ok_or_else(|| invalid(path, "empty key"))?;
    let Some(value) = value else {
        for part in parts {
            match object.object_value(part) {
                Some(inner) => object = inner,
                None => return Ok(root.to_string()),
            }
        }
        if let Some(prop) = object.get(leaf) {
            prop.remove();
        }
        return Ok(root.to_string());
    };
    for part in parts {
        object = object
            .object_value_or_create(part)
            .ok_or_else(|| invalid(path, format!("{part} is not an object")))?;
    }
    let new = input(value);
    match object.get(leaf) {
        Some(prop) => prop.set_value(new),
        None => {
            object.append(leaf, new);
        }
    }
    Ok(root.to_string())
}

fn input(value: &serde_json::Value) -> jsonc_parser::cst::CstInputValue {
    use jsonc_parser::cst::CstInputValue as I;
    use serde_json::Value as J;
    match value {
        J::Null => I::Null,
        J::Bool(b) => I::Bool(*b),
        J::Number(n) => I::Number(n.to_string()),
        J::String(s) => I::String(s.clone()),
        J::Array(items) => I::Array(items.iter().map(input).collect()),
        J::Object(map) => I::Object(map.iter().map(|(k, v)| (k.clone(), input(v))).collect()),
    }
}

fn edit_json(
    path: &Path,
    existing: Option<&str>,
    key: &str,
    value: Option<&serde_json::Value>,
) -> Result<String, SettingsError> {
    let mut root: serde_json::Value =
        serde_json::from_str(existing.unwrap_or("{}")).map_err(|e| invalid(path, e))?;
    let Some(new) = value.cloned() else {
        let mut node = root.get_mut("settings");
        let mut parts: Vec<&str> = key.split('.').collect();
        let leaf = parts.pop().ok_or_else(|| invalid(path, "empty key"))?;
        for part in parts {
            node = node.and_then(|n| n.get_mut(part));
        }
        let removed = node
            .and_then(|n| n.as_object_mut())
            .and_then(|o| o.remove(leaf));
        if removed.is_none() {
            return Ok(existing.unwrap_or_default().to_string());
        }
        let mut out = serde_json::to_string_pretty(&root).map_err(|e| invalid(path, e))?;
        out.push('\n');
        return Ok(out);
    };
    let mut node = root
        .as_object_mut()
        .ok_or_else(|| invalid(path, "the workspace file is not an object"))?
        .entry("settings")
        .or_insert_with(|| serde_json::json!({}));
    let mut parts: Vec<&str> = key.split('.').collect();
    let leaf = parts.pop().ok_or_else(|| invalid(path, "empty key"))?;
    for part in parts {
        let object = node
            .as_object_mut()
            .ok_or_else(|| invalid(path, format!("settings.{part} is not an object")))?;
        node = object.entry(part).or_insert_with(|| serde_json::json!({}));
    }
    node.as_object_mut()
        .ok_or_else(|| invalid(path, format!("{key} is not inside an object")))?
        .insert(leaf.to_string(), new);
    let mut out = serde_json::to_string_pretty(&root).map_err(|e| invalid(path, e))?;
    out.push('\n');
    Ok(out)
}

/// Writes through a temporary file in the same folder and renames it.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), SettingsError> {
    let io = |source| SettingsError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(io)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &Path) -> SettingsStore {
        SettingsStore::new(dir.join("config/coris/settings.json"))
    }

    #[test]
    fn writing_one_key_keeps_comments_order_and_indentation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let before = "// my settings\n{\n    \"lsp\": { \"auto_download\": false }, // on\n    \"files\": {\n        // keep\n        \"hide_ignored\": true, // old\n    },\n}\n";
        std::fs::write(&file, before).unwrap();
        let mut s = store(dir.path());
        s.write(Scope::User, "files.hide_ignored", false.into())
            .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            text,
            before.replace("\"hide_ignored\": true", "\"hide_ignored\": false")
        );
        assert!(!s.resolve(None).files.hide_ignored);
        assert!(!s.resolve(None).lsp.auto_download);
    }

    #[test]
    fn a_new_key_is_added_and_the_comments_stay() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "{\n  // first\n  \"lsp\": { \"auto_download\": false }\n}\n",
        )
        .unwrap();
        let mut s = store(dir.path());
        s.write(Scope::User, "files.hide_ignored", false.into())
            .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("{\n  // first\n  \"lsp\": { \"auto_download\": false },\n"));
        assert!(s.errors().is_empty());
        assert!(!s.resolve(None).files.hide_ignored);
        assert!(!s.resolve(None).lsp.auto_download);
    }

    #[test]
    fn a_file_that_does_not_parse_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ \"files\": ").unwrap();
        let mut s = store(dir.path());
        let err = s
            .write(Scope::User, "files.hide_ignored", false.into())
            .unwrap_err();
        assert!(matches!(err, SettingsError::Invalid { .. }));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"files\": ");
        assert!(s.last_written().is_none());
    }

    #[test]
    fn a_parent_that_is_not_an_object_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ \"files\": 3 }").unwrap();
        let mut s = store(dir.path());
        let err = s
            .write(Scope::User, "files.hide_ignored", false.into())
            .unwrap_err();
        assert!(matches!(err, SettingsError::Invalid { .. }));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"files\": 3 }");
    }

    #[test]
    fn a_read_only_file_is_left_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{}").unwrap();
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
        let mut s = store(dir.path());
        let err = s
            .write(Scope::User, "files.hide_ignored", false.into())
            .unwrap_err();
        assert!(matches!(err, SettingsError::Io { .. }));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        assert!(s.last_written().is_none());
    }

    #[test]
    fn last_written_names_the_file_of_the_last_write() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        assert!(s.last_written().is_none());
        s.write(Scope::User, "files.hide_ignored", false.into())
            .unwrap();
        assert_eq!(
            s.last_written(),
            Some(dir.path().join("config/coris/settings.json").as_path())
        );
        s.write(Scope::Project(&root), "files.hide_ignored", true.into())
            .unwrap();
        assert_eq!(
            s.last_written(),
            Some(root.join(".coris/settings.json").as_path())
        );
    }

    #[test]
    fn editor_keys_can_be_written_to_a_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        s.write(Scope::User, "editor.auto_save", "on_focus_change".into())
            .unwrap();
        s.write(Scope::User, "editor.confirm_close_unsaved", false.into())
            .unwrap();
        let e = s.resolve(None).editor;
        assert_eq!(e.auto_save, crate::AutoSave::OnFocusChange);
        assert!(!e.confirm_close_unsaved);
    }

    #[test]
    fn a_missing_file_and_its_folder_are_created() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let written = s
            .write(Scope::User, "startup.open", "welcome".into())
            .unwrap();
        assert_eq!(written, dir.path().join("config/coris/settings.json"));
        assert_eq!(s.resolve(None).startup.open, crate::StartupOpen::Welcome);
    }

    #[test]
    fn lsp_switches_are_written_in_the_user_file_under_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api.v2");
        let other = dir.path().join("web");
        std::fs::create_dir_all(&root).unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "// mine\n{ \"files\": { \"hide_ignored\": false } }\n",
        )
        .unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        assert_eq!(s.write_lsp_switch(&root, None, true).unwrap(), file);
        s.write_lsp_switch(&other, None, true).unwrap();
        s.write_lsp_switch(&root, Some("taplo"), false).unwrap();
        s.write_lsp_switch(&other, None, false).unwrap();
        let lsp = s.resolve(Some(&root)).lsp;
        assert!(lsp.is_folder_on(&root));
        assert!(!lsp.is_folder_on(&other));
        assert!(!lsp.is_server_enabled(&root, "taplo"));
        assert!(lsp.is_server_enabled(&root, "rust-analyzer"));
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("// mine"), "{text}");
        assert!(!s.resolve(None).files.hide_ignored);
        assert!(
            !root.join(".coris").exists(),
            "nothing is written in the folder"
        );
    }

    #[test]
    fn a_project_layer_is_written_to_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        s.write(Scope::Project(&root), "files.hide_ignored", false.into())
            .unwrap();
        assert!(root.join(".coris/settings.json").exists());
        assert!(!s.resolve(Some(&root)).files.hide_ignored);
        assert!(s.resolve(None).files.hide_ignored);
    }

    #[test]
    fn the_workspace_layer_edits_only_the_settings_key_and_keeps_order() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "zeta" }, { "path": "alpha" }], "extra": 1 }"#,
        )
        .unwrap();
        let mut s = store(dir.path());
        s.set_workspace(Some(file.clone()), crate::Table::new());
        s.write(Scope::Workspace, "files.hide_ignored", false.into())
            .unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(json["settings"]["files"]["hide_ignored"], false);
        assert_eq!(json["folders"][0]["path"], "zeta");
        assert_eq!(json["extra"], 1);
        let keys: Vec<_> = json.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["folders", "extra", "settings"]);
        assert!(!s.resolve(None).files.hide_ignored);
    }

    #[test]
    fn collapsed_folders_keep_the_rest_of_the_workspace_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        let mut json = serde_json::json!({
            "folders": [{ "path": "zeta" }, { "path": "alpha" }],
            "settings": { "lsp": { "servers": { "x": { "enabled": false } } }, "y": 1 },
            "extra": 1
        });
        std::fs::write(&file, json.to_string()).unwrap();
        let mut s = store(dir.path());
        s.set_workspace(Some(file.clone()), crate::Table::new());
        let list = serde_json::json!(["zeta"]);
        s.write(Scope::Workspace, "lsp.collapsed_folders", list.clone())
            .unwrap();
        json["settings"]["lsp"]["collapsed_folders"] = list;
        let after: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after, json);
    }

    #[test]
    fn user_only_keys_cannot_be_written_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            crate::Table::new(),
        );
        for scope in [Scope::Workspace, Scope::Project(&root)] {
            let err = s
                .write(scope, "startup.open", "welcome".into())
                .unwrap_err();
            assert!(matches!(err, SettingsError::UserOnly { .. }));
        }
        assert!(!root.join(".coris/settings.json").exists());
    }

    #[test]
    fn writing_without_a_workspace_file_or_project_fails() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(matches!(
            s.write(Scope::Workspace, "files.hide_ignored", true.into()),
            Err(SettingsError::NoWorkspaceFile)
        ));
        assert!(matches!(
            s.write(
                Scope::Project(dir.path()),
                "files.hide_ignored",
                true.into()
            ),
            Err(SettingsError::UnknownProject(_))
        ));
    }

    #[test]
    fn remove_takes_one_key_out_and_keeps_comments_and_siblings() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let before = "// mine\n{\n  \"files\": {\n    // keep\n    \"hide_ignored\": false,\n  },\n  \"lsp\": { \"auto_download\": false },\n}\n";
        std::fs::write(&file, before).unwrap();
        let mut s = store(dir.path());
        assert!(!s.resolve(None).files.hide_ignored);
        let written = s.remove(Scope::User, "files.hide_ignored").unwrap();
        assert_eq!(written, file);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("hide_ignored"), "{text}");
        assert!(
            text.contains("// mine") && text.contains("\"lsp\""),
            "{text}"
        );
        assert!(s.errors().is_empty());
        assert!(s.resolve(None).files.hide_ignored);
        assert!(!s.resolve(None).lsp.auto_download);
        assert_eq!(s.last_written(), Some(file.as_path()));
    }

    #[test]
    fn remove_from_the_workspace_file_keeps_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [], "settings": { "files": { "hide_ignored": false }, "lsp": { "enabled": true } } }"#,
        )
        .unwrap();
        let mut s = store(dir.path());
        s.set_workspace(Some(file.clone()), crate::Table::new());
        s.reload(&file);
        assert!(!s.resolve(None).files.hide_ignored);
        s.remove(Scope::Workspace, "files.hide_ignored").unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(json["settings"]["files"].get("hide_ignored").is_none());
        assert_eq!(json["settings"]["lsp"]["enabled"], true);
        assert!(s.resolve(None).files.hide_ignored);
    }

    #[test]
    fn removing_a_missing_key_or_file_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.json");
        let mut s = store(dir.path());
        assert_eq!(s.remove(Scope::User, "files.hide_ignored").unwrap(), file);
        assert!(!file.exists());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let before = "{\n  // only\n  \"lsp\": { \"auto_download\": false }\n}\n";
        std::fs::write(&file, before).unwrap();
        s.reload(&file);
        s.remove(Scope::User, "files.hide_ignored").unwrap();
        s.remove(Scope::User, "lsp.servers").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    }

    #[test]
    fn remove_leaves_a_file_that_does_not_parse_and_refuses_user_only_keys() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        let file = root.join(".coris/settings.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "{ \"files\": ").unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        assert!(matches!(
            s.remove(Scope::Project(&root), "files.hide_ignored"),
            Err(SettingsError::Invalid { .. })
        ));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ \"files\": ");
        assert!(matches!(
            s.remove(Scope::Project(&root), "startup.open"),
            Err(SettingsError::UserOnly { .. })
        ));
    }
}
