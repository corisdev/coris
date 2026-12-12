//! Writing one value to one layer.

use std::path::{Path, PathBuf};
use std::str::FromStr as _;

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

fn is_user_only(key: &str) -> bool {
    USER_ONLY
        .iter()
        .any(|k| key == *k || key.strip_prefix(k).is_some_and(|r| r.starts_with('.')))
}

impl SettingsStore {
    /// Sets `key` (dotted, for example `files.hide_ignored`) in one layer and
    /// returns the file written. Other keys, their order and the comments of
    /// a TOML file stay as they are; the file and its folder are created when
    /// missing. The layer is re-read, so [`SettingsStore::resolve`] returns
    /// the new value.
    pub fn write(
        &mut self,
        scope: Scope<'_>,
        key: &str,
        value: toml::Value,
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
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(source) => {
                return Err(SettingsError::Io { path, source });
            }
        };
        let text = if scope == Scope::Workspace {
            edit_json(&path, existing.as_deref(), key, &value)?
        } else {
            edit_toml(&path, existing.as_deref(), key, &value)?
        };
        write_atomic(&path, &text)?;
        self.reload(&path);
        Ok(path)
    }
}

fn invalid(path: &Path, message: impl ToString) -> SettingsError {
    SettingsError::Invalid {
        path: path.to_path_buf(),
        message: message.to_string(),
    }
}

fn edit_toml(
    path: &Path,
    existing: Option<&str>,
    key: &str,
    value: &toml::Value,
) -> Result<String, SettingsError> {
    if value.is_table() {
        return Err(invalid(path, "a table cannot be written as one value"));
    }
    let mut doc = toml_edit::DocumentMut::from_str(existing.unwrap_or(""))
        .map_err(|e| invalid(path, e.message()))?;
    let new =
        toml_edit::Value::from_str(&value.to_string()).map_err(|e| invalid(path, e.to_string()))?;
    let mut parts: Vec<&str> = key.split('.').collect();
    let leaf = parts.pop().ok_or_else(|| invalid(path, "empty key"))?;
    let mut table = doc.as_table_mut();
    for part in parts {
        let entry = table
            .entry(part)
            .or_insert_with(|| toml_edit::Item::Table(toml_edit::Table::new()));
        table = entry
            .as_table_mut()
            .ok_or_else(|| invalid(path, format!("{part} is not a table")))?;
    }
    match table.get_mut(leaf) {
        // Keeps the comment after the old value.
        Some(item) if item.is_value() => {
            let decor = item.as_value().map(|v| v.decor().clone());
            let mut new = new;
            if let Some(decor) = decor {
                *new.decor_mut() = decor;
            }
            *item = toml_edit::Item::Value(new);
        }
        _ => {
            table.insert(leaf, toml_edit::Item::Value(new));
        }
    }
    Ok(doc.to_string())
}

fn edit_json(
    path: &Path,
    existing: Option<&str>,
    key: &str,
    value: &toml::Value,
) -> Result<String, SettingsError> {
    let mut root: serde_json::Value =
        serde_json::from_str(existing.unwrap_or("{}")).map_err(|e| invalid(path, e))?;
    let new = serde_json::to_value(value).map_err(|e| invalid(path, e))?;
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
fn write_atomic(path: &Path, text: &str) -> Result<(), SettingsError> {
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
        SettingsStore::new(dir.join("config/coris/settings.toml"))
    }

    #[test]
    fn writing_one_key_keeps_comments_and_other_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config/coris/settings.toml");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "# my settings\n[lsp]\nenabled = true # on\n\n[files]\n# keep\nhide_ignored = true # old\n",
        )
        .unwrap();
        let mut s = store(dir.path());
        s.write(Scope::User, "files.hide_ignored", false.into())
            .unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            text,
            "# my settings\n[lsp]\nenabled = true # on\n\n[files]\n# keep\nhide_ignored = false # old\n"
        );
        assert!(!s.resolve(None).files.hide_ignored);
        assert!(s.resolve(None).lsp.enabled);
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
        assert_eq!(written, dir.path().join("config/coris/settings.toml"));
        assert_eq!(s.resolve(None).startup.open, crate::StartupOpen::Welcome);
    }

    #[test]
    fn a_project_layer_is_written_to_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        s.write(Scope::Project(&root), "lsp.enabled", true.into())
            .unwrap();
        assert!(root.join(".coris/settings.toml").exists());
        assert!(s.resolve(Some(&root)).lsp.enabled);
        assert!(!s.resolve(None).lsp.enabled);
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
        s.set_workspace(Some(file.clone()), toml::Table::new());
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
    fn user_only_keys_cannot_be_written_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(&root).unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            toml::Table::new(),
        );
        for scope in [Scope::Workspace, Scope::Project(&root)] {
            let err = s
                .write(scope, "startup.open", "welcome".into())
                .unwrap_err();
            assert!(matches!(err, SettingsError::UserOnly { .. }));
        }
        assert!(!root.join(".coris/settings.toml").exists());
    }

    #[test]
    fn writing_without_a_workspace_file_or_project_fails() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(matches!(
            s.write(Scope::Workspace, "lsp.enabled", true.into()),
            Err(SettingsError::NoWorkspaceFile)
        ));
        assert!(matches!(
            s.write(Scope::Project(dir.path()), "lsp.enabled", true.into()),
            Err(SettingsError::UnknownProject(_))
        ));
    }
}
