//! Reading and writing `*.coris-workspace` files.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Workspace, WorkspaceError, canonical, folder_name};

/// One entry of `folders` in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct WorkspaceFolder {
    /// Absolute, or relative to the workspace file.
    path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> WorkspaceError + '_ {
    |source| WorkspaceError::Io {
        path: path.to_path_buf(),
        source,
    }
}

impl Workspace {
    /// Opens a workspace file. A folder that does not exist is kept and
    /// marked unavailable; the others load. Reads files only.
    pub fn open_file(path: &Path) -> Result<Self, WorkspaceError> {
        let text = std::fs::read_to_string(path).map_err(io(path))?;
        let parse = |line, column, message: String| WorkspaceError::Parse {
            path: path.to_path_buf(),
            line,
            column,
            message,
        };
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| parse(e.line(), e.column(), e.to_string()))?;
        let serde_json::Value::Object(mut object) = value else {
            return Err(parse(1, 1, "the file is not a JSON object".into()));
        };
        let folders: Vec<WorkspaceFolder> = match object.remove("folders") {
            Some(v) => serde_json::from_value(v).map_err(|e| parse(0, 0, e.to_string()))?,
            None => Vec::new(),
        };
        let settings = match object.remove("settings") {
            Some(serde_json::Value::Object(settings)) => settings,
            _ => serde_json::Map::new(),
        };

        let base = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        let base = canonical(&base);
        let mut workspace = Self {
            file: Some(base.join(path.file_name().unwrap_or_default())),
            settings,
            extra: object,
            ..Self::default()
        };
        for folder in folders {
            let abs = if folder.path.is_absolute() {
                folder.path
            } else {
                base.join(folder.path)
            };
            let root = canonical(&abs);
            if workspace.projects.iter().all(|p| p.root != root) {
                workspace.push(root, folder.name);
            }
        }
        Ok(workspace)
    }

    /// Saves to `path` and makes it the workspace's file. A folder under the
    /// file's directory is written relative to it, so the file can move with
    /// its folders; others are written absolute.
    pub fn save_as(&mut self, path: &Path) -> Result<(), WorkspaceError> {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        let base = canonical(&dir);
        let folders: Vec<WorkspaceFolder> = self
            .projects
            .iter()
            .map(|p| WorkspaceFolder {
                path: match p.root.strip_prefix(&base) {
                    Ok(rel) if !rel.as_os_str().is_empty() => rel.to_path_buf(),
                    _ => p.root.clone(),
                },
                name: (p.name != folder_name(&p.root)).then(|| p.name.clone()),
            })
            .collect();

        let mut object = serde_json::Map::new();
        object.insert(
            "folders".into(),
            serde_json::to_value(folders).expect("folders serialize"),
        );
        object.insert(
            "settings".into(),
            serde_json::Value::Object(self.settings.clone()),
        );
        for (key, value) in &self.extra {
            object.entry(key.clone()).or_insert_with(|| value.clone());
        }
        let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(object))
            .expect("workspace serializes");
        text.push('\n');

        let file = base.join(path.file_name().unwrap_or_default());
        let tmp = file.with_extension("coris-workspace.tmp");
        std::fs::write(&tmp, text).map_err(io(&tmp))?;
        std::fs::rename(&tmp, &file).map_err(io(&file))?;
        self.file = Some(file);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(dir: &Path, names: &[&str]) {
        for n in names {
            std::fs::create_dir_all(dir.join(n)).unwrap();
        }
    }

    #[test]
    fn relative_folders_resolve_against_the_file_and_survive_a_move() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["proj/api", "proj/web"]);
        let file = dir.path().join("proj/w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "api" }, { "path": "web", "name": "Web" }] }"#,
        )
        .unwrap();
        let ws = Workspace::open_file(&file).unwrap();
        assert_eq!(ws.projects.len(), 2);
        assert_eq!(ws.projects[0].root, canonical(&dir.path().join("proj/api")));
        assert_eq!(ws.projects[1].name, "Web");
        assert_eq!(ws.name(), "w");

        // Moved together with its folders.
        std::fs::rename(dir.path().join("proj"), dir.path().join("moved")).unwrap();
        let moved = Workspace::open_file(&dir.path().join("moved/w.coris-workspace")).unwrap();
        assert!(moved.projects.iter().all(|p| p.available));
        assert_eq!(
            moved.projects[0].root,
            canonical(&dir.path().join("moved/api"))
        );
    }

    #[test]
    fn a_missing_folder_is_kept_unavailable_and_the_rest_load() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["here"]);
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "gone" }, { "path": "here" }] }"#,
        )
        .unwrap();
        let ws = Workspace::open_file(&file).unwrap();
        assert_eq!(ws.projects.len(), 2);
        assert!(!ws.projects[0].available);
        assert_eq!(ws.projects[0].name, "gone");
        assert!(ws.projects[1].available);
    }

    #[test]
    fn saving_and_opening_again_keeps_order_names_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["ws/api", "outside/web", "ws/zeta"]);
        let mut ws = Workspace::single(dir.path().join("ws/zeta"));
        ws.add_folder(dir.path().join("outside/web")).unwrap();
        ws.add_folder(dir.path().join("ws/api")).unwrap();
        ws.projects[1].name = "Web".into();
        ws.settings = serde_json::json!({ "files": { "hide_ignored": false } })
            .as_object()
            .cloned()
            .unwrap();
        let file = dir.path().join("ws/shop.coris-workspace");
        ws.save_as(&file).unwrap();
        assert_eq!(ws.file, Some(canonical(&file)));
        assert_eq!(ws.key(), Some(crate::WorkspaceKey::file(&file)));

        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(json["folders"][0], serde_json::json!({ "path": "zeta" }));
        assert_eq!(json["folders"][2]["path"], "api");
        let web = &json["folders"][1];
        assert!(Path::new(web["path"].as_str().unwrap()).is_absolute());
        assert_eq!(web["name"], "Web");

        let back = Workspace::open_file(&file).unwrap();
        let roots = |w: &Workspace| {
            w.projects
                .iter()
                .map(|p| (p.root.clone(), p.name.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(roots(&back), roots(&ws));
        assert_eq!(back.settings, ws.settings);
    }

    #[test]
    fn unknown_top_level_keys_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(&file, r#"{ "folders": [], "future": { "a": 1 } }"#).unwrap();
        let mut ws = Workspace::open_file(&file).unwrap();
        ws.save_as(&file).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(json["future"]["a"], 1);
    }

    #[test]
    fn a_json_error_names_the_line_and_column() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(&file, "{\n  \"folders\": [,]\n}").unwrap();
        match Workspace::open_file(&file) {
            Err(WorkspaceError::Parse { line, column, .. }) => {
                assert_eq!(line, 2);
                assert!(column > 1);
            }
            other => panic!("expected a parse error, got {other:?}"),
        }
        assert!(matches!(
            Workspace::open_file(&dir.path().join("none")),
            Err(WorkspaceError::Io { .. })
        ));
    }

    #[test]
    fn the_same_folder_listed_twice_loads_once() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["a"]);
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "a" }, { "path": "./a" }] }"#,
        )
        .unwrap();
        assert_eq!(Workspace::open_file(&file).unwrap().projects.len(), 1);
    }
}
