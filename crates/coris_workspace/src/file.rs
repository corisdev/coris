//! Reading and writing `*.coris-workspace` files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Workspace, WorkspaceError, canonical, folder_name};

/// The key under `settings.lsp` with the folders collapsed in the language
/// servers panel (`083`).
const COLLAPSED: &str = "collapsed_folders";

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

/// The file's JSON object.
fn read_object(path: &Path) -> Result<serde_json::Map<String, serde_json::Value>, WorkspaceError> {
    let text = std::fs::read_to_string(path).map_err(io(path))?;
    let parse = |line, column, message: String| WorkspaceError::Parse {
        path: path.to_path_buf(),
        line,
        column,
        message,
    };
    match serde_json::from_str(&text) {
        Ok(serde_json::Value::Object(object)) => Ok(object),
        Ok(_) => Err(parse(1, 1, "the file is not a JSON object".into())),
        Err(e) => Err(parse(e.line(), e.column(), e.to_string())),
    }
}

/// Replaces `file` in one step, so it is never seen half written.
fn write_object(
    file: &Path,
    object: serde_json::Map<String, serde_json::Value>,
) -> Result<(), WorkspaceError> {
    let mut text = serde_json::to_string_pretty(&serde_json::Value::Object(object))
        .expect("workspace serializes");
    text.push('\n');
    let tmp = file.with_extension("coris-workspace.tmp");
    let written = std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, file))
        .map_err(io(file));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The folder a workspace file is in, which its relative folders start from.
fn base_of(path: &Path) -> PathBuf {
    canonical(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
}

/// How `root` is written in a file in `base`: relative when it is under it.
fn written_path(root: &Path, base: &Path) -> PathBuf {
    match root.strip_prefix(base) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_path_buf(),
        _ => root.to_path_buf(),
    }
}

impl Workspace {
    /// The folders that `value`, the file's `lsp.collapsed_folders`, names
    /// (`083`). Anything else in it is ignored.
    pub fn collapsed_from(&self, value: Option<&serde_json::Value>) -> HashSet<PathBuf> {
        let (Some(file), Some(serde_json::Value::Array(list))) = (&self.file, value) else {
            return HashSet::new();
        };
        let base = base_of(file);
        let named: HashSet<PathBuf> = list
            .iter()
            .filter_map(|v| v.as_str())
            // An absolute path replaces `base`.
            .map(|path| canonical(&base.join(path)))
            .collect();
        self.projects
            .iter()
            .filter(|p| named.contains(&p.root))
            .map(|p| p.root.clone())
            .collect()
    }

    /// `collapsed` as `lsp.collapsed_folders` holds it: the workspace's own
    /// folders, in order, written as in `folders`. `None` without a file.
    pub fn collapsed_value(&self, collapsed: &HashSet<PathBuf>) -> Option<serde_json::Value> {
        let base = base_of(self.file.as_deref()?);
        let paths: Vec<PathBuf> = self
            .projects
            .iter()
            .filter(|p| collapsed.contains(&p.root))
            .map(|p| written_path(&p.root, &base))
            .collect();
        serde_json::to_value(paths).ok()
    }

    /// Opens a workspace file. A folder that does not exist is kept and
    /// marked unavailable; the others load. Reads files only.
    pub fn open_file(path: &Path) -> Result<Self, WorkspaceError> {
        let mut object = read_object(path)?;
        let folders: Vec<WorkspaceFolder> = match object.remove("folders") {
            Some(v) => serde_json::from_value(v).map_err(|e| WorkspaceError::Parse {
                path: path.to_path_buf(),
                line: 0,
                column: 0,
                message: e.to_string(),
            })?,
            None => Vec::new(),
        };
        let settings = match object.remove("settings") {
            Some(serde_json::Value::Object(settings)) => settings,
            _ => serde_json::Map::new(),
        };

        let base = base_of(path);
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

    /// The `folders` of a file in `base`. A folder under `base` is written
    /// relative to it, so the file can move with its folders; others are
    /// written absolute.
    fn folder_list(&self, base: &Path) -> serde_json::Value {
        let folders: Vec<WorkspaceFolder> = self
            .projects
            .iter()
            .map(|p| WorkspaceFolder {
                path: written_path(&p.root, base),
                name: (p.name != folder_name(&p.root)).then(|| p.name.clone()),
            })
            .collect();
        serde_json::to_value(folders).expect("folders serialize")
    }

    /// The whole file from memory.
    fn object(&self, base: &Path) -> serde_json::Map<String, serde_json::Value> {
        let mut object = serde_json::Map::new();
        object.insert("folders".into(), self.folder_list(base));
        object.insert(
            "settings".into(),
            serde_json::Value::Object(self.settings.clone()),
        );
        for (key, value) in &self.extra {
            object.entry(key.clone()).or_insert_with(|| value.clone());
        }
        object
    }

    /// Writes the folders to the workspace's file, if it has one. The rest
    /// of the file stays as it is on disk, where Settings also writes; a
    /// file that does not parse, or is read-only, is left alone (`060`).
    pub fn write_folders(&self) -> Result<(), WorkspaceError> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let base = base_of(file);
        let object = match read_object(file) {
            Ok(mut object) => {
                object.insert("folders".into(), self.folder_list(&base));
                object
            }
            Err(WorkspaceError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                self.object(&base)
            }
            Err(e) => return Err(e),
        };
        // Replacing the file would get around its read-only mark.
        if std::fs::metadata(file).is_ok_and(|m| m.permissions().readonly()) {
            return Err(io(file)(std::io::ErrorKind::PermissionDenied.into()));
        }
        // A link to the file stays a link.
        write_object(&canonical(file), object)
    }

    /// Saves to `path` and makes it the workspace's file, with the settings
    /// and unknown keys the current file has on disk. An Untitled workspace
    /// saved elsewhere is no longer one.
    pub fn save_as(&mut self, path: &Path) -> Result<(), WorkspaceError> {
        let base = base_of(path);
        let mut next = self.clone();
        if let Some(mut object) = self.file.as_deref().and_then(|f| read_object(f).ok()) {
            object.remove("folders");
            next.settings = match object.remove("settings") {
                Some(serde_json::Value::Object(settings)) => settings,
                _ => serde_json::Map::new(),
            };
            next.extra = object;
        }
        let file = base.join(path.file_name().unwrap_or_default());
        // Relative to the old file's folder until here.
        let list = next.settings.get("lsp").and_then(|lsp| lsp.get(COLLAPSED));
        let collapsed = list
            .is_some_and(|v| v.is_array())
            .then(|| self.collapsed_from(list));
        next.untitled &= self.file.as_ref() == Some(&file);
        next.file = Some(file.clone());
        if let Some(value) = collapsed.and_then(|c| next.collapsed_value(&c))
            && let Some(serde_json::Value::Object(lsp)) = next.settings.get_mut("lsp")
        {
            lsp.insert(COLLAPSED.into(), value);
        }
        write_object(&file, next.object(&base))?;
        *self = next;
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

    fn json(file: &Path) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap()
    }

    fn no_temp_file(dir: &Path) -> bool {
        std::fs::read_dir(dir)
            .unwrap()
            .all(|e| e.unwrap().path().extension() != Some("tmp".as_ref()))
    }

    /// A workspace file with folder `a`, open, and folders `b` and
    /// `../out` to add.
    fn opened(dir: &Path, text: &str) -> (Workspace, PathBuf) {
        make(dir, &["ws/a", "ws/b", "out"]);
        let file = dir.join("ws/w.coris-workspace");
        std::fs::write(&file, text).unwrap();
        (Workspace::open_file(&file).unwrap(), file)
    }

    #[test]
    fn write_folders_changes_only_the_folders_of_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, file) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        // Changed on disk since it was opened.
        std::fs::write(
            &file,
            r#"{ "folders": [{ "path": "a" }], "settings": { "a": 1 }, "x": 2 }"#,
        )
        .unwrap();
        ws.add_folder(dir.path().join("ws/b")).unwrap();
        ws.add_folder(dir.path().join("out")).unwrap();
        ws.write_folders().unwrap();
        let out = canonical(&dir.path().join("out"));
        assert_eq!(
            json(&file),
            serde_json::json!({
                "folders": [{ "path": "a" }, { "path": "b" }, { "path": out }],
                "settings": { "a": 1 },
                "x": 2,
            })
        );
        let first = ws.projects[0].id;
        ws.remove_folder(first);
        ws.write_folders().unwrap();
        assert_eq!(json(&file)["folders"][0]["path"], "b");
        assert!(no_temp_file(&dir.path().join("ws")));
    }

    #[test]
    fn write_folders_without_a_file_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["a"]);
        let ws = Workspace::single(dir.path().join("a"));
        ws.write_folders().unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn write_folders_leaves_a_file_that_does_not_parse_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, file) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        let broken = r#"{ "folders": [,] }"#;
        std::fs::write(&file, broken).unwrap();
        ws.add_folder(dir.path().join("ws/b")).unwrap();
        assert!(matches!(
            ws.write_folders(),
            Err(WorkspaceError::Parse { .. })
        ));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
    }

    #[test]
    fn write_folders_writes_a_missing_file_from_memory() {
        let dir = tempfile::tempdir().unwrap();
        let (ws, file) = opened(
            dir.path(),
            r#"{ "folders": [{ "path": "a" }], "settings": { "a": 1 }, "x": 2 }"#,
        );
        let before = json(&file);
        std::fs::remove_file(&file).unwrap();
        ws.write_folders().unwrap();
        assert_eq!(json(&file), before);
    }

    #[test]
    fn a_failed_write_keeps_the_file_and_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, file) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        let before = json(&file);
        ws.add_folder(dir.path().join("ws/b")).unwrap();
        let fails = |ws: &Workspace| match ws.write_folders() {
            Err(WorkspaceError::Io { path, .. }) => {
                assert_eq!(path.file_name(), file.file_name());
            }
            other => panic!("expected an error, got {other:?}"),
        };
        // Something is in the way of the temporary file.
        let tmp = file.with_extension("coris-workspace.tmp");
        std::fs::create_dir(&tmp).unwrap();
        fails(&ws);
        std::fs::remove_dir(&tmp).unwrap();

        let writable = std::fs::metadata(&file).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&file, read_only).unwrap();
        fails(&ws);
        std::fs::set_permissions(&file, writable).unwrap();

        assert_eq!(json(&file), before);
        assert_eq!(ws.projects.len(), 2);
        assert!(no_temp_file(&dir.path().join("ws")));

        // The target cannot be replaced: the temporary file is cleaned up.
        assert!(ws.save_as(&dir.path().join("ws/a")).is_err());
        assert!(no_temp_file(&dir.path().join("ws")));
        assert_eq!(ws.name(), "w", "still the workspace of its own file");
    }

    #[cfg(unix)]
    #[test]
    fn write_folders_follows_a_link_to_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (_, file) = opened(dir.path(), r#"{ "folders": [] }"#);
        let link = dir.path().join("link.coris-workspace");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        let mut ws = Workspace::open_file(&link).unwrap();
        ws.add_folder(dir.path().join("out")).unwrap();
        ws.write_folders().unwrap();
        assert!(link.is_symlink());
        assert_eq!(json(&file)["folders"][0]["path"], "out");
    }

    #[test]
    fn save_as_takes_the_settings_the_file_has_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, file) = opened(
            dir.path(),
            r#"{ "folders": [{ "path": "a" }], "settings": { "a": 1 } }"#,
        );
        let newer = r#"{ "folders": [], "settings": { "a": 2 }, "x": 3 }"#;
        std::fs::write(&file, newer).unwrap();
        let other = dir.path().join("other.coris-workspace");
        ws.save_as(&other).unwrap();
        assert_eq!(json(&other)["settings"]["a"], 2);
        assert_eq!(json(&other)["x"], 3);
        assert_eq!(json(&other)["folders"][0]["path"], "ws/a");
        assert_eq!(ws.settings["a"], 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), newer, "untouched");

        // One that no longer parses: the settings read at open.
        std::fs::write(&other, "{").unwrap();
        ws.save_as(&dir.path().join("third.coris-workspace"))
            .unwrap();
        assert_eq!(ws.settings["a"], 2);
    }

    #[test]
    fn an_untitled_workspace_saved_elsewhere_is_a_saved_one() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["a", "b"]);
        let mut ws = Workspace::single(dir.path().join("a"));
        ws.add_folder(dir.path().join("b")).unwrap();
        ws.make_untitled(&dir.path().join("untitled")).unwrap();
        let own = ws.file.clone().unwrap();
        ws.save_as(&own).unwrap();
        assert!(ws.untitled, "its own file");
        ws.save_as(&dir.path().join("team.coris-workspace"))
            .unwrap();
        assert!(!ws.untitled);
        assert_eq!(ws.name(), "team");
    }

    fn roots(ws: &Workspace, names: &[&str]) -> HashSet<PathBuf> {
        ws.projects
            .iter()
            .filter(|p| names.contains(&p.name.as_str()))
            .map(|p| p.root.clone())
            .collect()
    }

    #[test]
    fn collapsed_folders_are_written_as_folders_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, _) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        ws.add_folder(dir.path().join("ws/b")).unwrap();
        ws.add_folder(dir.path().join("out")).unwrap();
        let mut collapsed = roots(&ws, &["b", "out"]);
        let out = canonical(&dir.path().join("out"));
        // A folder that left the workspace is dropped.
        collapsed.insert(dir.path().join("gone"));
        let value = ws.collapsed_value(&collapsed).unwrap();
        assert_eq!(value, serde_json::json!(["b", out]));
        assert_eq!(ws.collapsed_from(Some(&value)), roots(&ws, &["b", "out"]));
        assert_eq!(
            ws.collapsed_value(&HashSet::new()),
            Some(serde_json::json!([]))
        );
    }

    #[test]
    fn collapsed_folders_ignore_what_names_no_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (ws, _) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        let value = serde_json::json!(["./a", "b", "missing", 3, null]);
        assert_eq!(ws.collapsed_from(Some(&value)), roots(&ws, &["a"]));
        for wrong in [serde_json::json!("a"), serde_json::json!({ "a": true })] {
            assert!(ws.collapsed_from(Some(&wrong)).is_empty());
        }
        assert!(ws.collapsed_from(None).is_empty());
    }

    #[test]
    fn collapsed_folders_of_one_name_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["other/a"]);
        let (mut ws, _) = opened(dir.path(), r#"{ "folders": [{ "path": "a" }] }"#);
        ws.add_folder(dir.path().join("other/a")).unwrap();
        let first = HashSet::from([ws.projects[0].root.clone()]);
        let value = ws.collapsed_value(&first).unwrap();
        assert_eq!(value, serde_json::json!(["a"]));
        assert_eq!(ws.collapsed_from(Some(&value)), first);
    }

    #[test]
    fn a_workspace_without_a_file_has_no_collapsed_folders() {
        let dir = tempfile::tempdir().unwrap();
        make(dir.path(), &["a"]);
        let ws = Workspace::single(dir.path().join("a"));
        assert_eq!(ws.collapsed_value(&roots(&ws, &["a"])), None);
        assert!(
            ws.collapsed_from(Some(&serde_json::json!(["a"])))
                .is_empty()
        );
    }

    #[test]
    fn save_as_rewrites_the_collapsed_folders_for_the_new_place() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, _) = opened(
            dir.path(),
            r#"{ "folders": [{ "path": "a" }, { "path": "b" }],
                 "settings": { "lsp": { "collapsed_folders": ["a"], "x": 1 }, "y": 2 } }"#,
        );
        let a = roots(&ws, &["a"]);
        make(dir.path(), &["elsewhere"]);
        let target = dir.path().join("elsewhere/w.coris-workspace");
        ws.save_as(&target).unwrap();
        let settings = json(&target)["settings"].clone();
        assert_eq!(settings["lsp"]["x"], 1);
        assert_eq!(settings["y"], 2);
        let value = &settings["lsp"]["collapsed_folders"];
        assert_eq!(ws.collapsed_from(Some(value)), a);
        assert_eq!(ws.collapsed_value(&a).as_ref(), Some(value));

        // Back beside its folders, absolute paths become relative again.
        ws.save_as(&dir.path().join("ws/back.coris-workspace"))
            .unwrap();
        let back = json(&dir.path().join("ws/back.coris-workspace"));
        assert_eq!(
            back["settings"]["lsp"]["collapsed_folders"],
            serde_json::json!(["a"])
        );
    }

    #[test]
    fn save_as_copies_a_collapsed_value_that_is_not_a_list() {
        let dir = tempfile::tempdir().unwrap();
        let (mut ws, _) = opened(
            dir.path(),
            r#"{ "folders": [{ "path": "a" }], "settings": { "lsp": { "collapsed_folders": 3 } } }"#,
        );
        let target = dir.path().join("out/w.coris-workspace");
        ws.save_as(&target).unwrap();
        assert_eq!(
            json(&target)["settings"]["lsp"],
            serde_json::json!({ "collapsed_folders": 3 })
        );
    }
}
