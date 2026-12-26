//! Reading, merging and reloading the three settings layers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::write::is_user_only;
use crate::{AgentSettings, FontSize, Scope, Settings, SettingsScope, Table, USER_ONLY};

/// Where and why a settings file could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerError {
    pub path: PathBuf,
    /// 1-based; 0 when the error has no position.
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// One source of settings values.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub scope: SettingsScope,
    /// The file it was read from (the workspace file for the workspace layer).
    pub path: PathBuf,
    /// The last valid content; empty when the file is missing.
    pub table: Table,
    /// The last parse error, cleared by a valid read.
    pub error: Option<LayerError>,
    /// Problems with valid content: `agents` outside the user layer, or an
    /// agent entry that does not read.
    pub notes: Vec<LayerError>,
}

impl Layer {
    fn new(scope: SettingsScope, path: PathBuf) -> Self {
        let mut layer = Self {
            scope,
            path,
            table: Table::new(),
            error: None,
            notes: Vec::new(),
        };
        layer.read();
        layer
    }

    /// Re-reads the file. True when the content changed.
    fn read(&mut self) -> bool {
        let result = match std::fs::read_to_string(&self.path) {
            Ok(text) => match self.scope {
                SettingsScope::Workspace => parse_workspace(&self.path, &text),
                _ => parse_jsonc(&self.path, &text),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Table::new()),
            Err(e) => Err(LayerError {
                path: self.path.clone(),
                line: 0,
                column: 0,
                message: e.to_string(),
            }),
        };
        match result {
            Ok(table) => {
                self.error = None;
                let changed = table != self.table;
                self.table = table;
                self.check();
                changed
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }
}

impl Layer {
    /// Recomputes [`Layer::notes`] from the table.
    fn check(&mut self) {
        self.notes.clear();
        let Some(agents) = self.table.get("agents") else {
            return;
        };
        let note = |message: String| LayerError {
            path: self.path.clone(),
            line: 0,
            column: 0,
            message,
        };
        if self.scope != SettingsScope::User {
            self.notes.push(note(
                "agents can only be defined in the user settings".into(),
            ));
            return;
        }
        let Value::Object(agents) = agents else {
            self.notes.push(note("`agents` must be an object".into()));
            return;
        };
        for (id, entry) in agents {
            if let Err(e) = serde_json::from_value::<AgentSettings>(entry.clone()) {
                self.notes.push(note(format!("agents.{id}: {e}")));
            }
        }
    }
}

/// Reads a user or project file: JSON with comments and trailing commas.
/// An empty file is an empty layer.
fn parse_jsonc(path: &Path, text: &str) -> Result<Table, LayerError> {
    let error = |line, column, message: String| LayerError {
        path: path.to_path_buf(),
        line,
        column,
        message,
    };
    let value: Value =
        jsonc_parser::parse_to_serde_value(text, &jsonc_parser::ParseOptions::default())
            .map_err(|e| error(e.line_display(), e.column_display(), e.kind().to_string()))?;
    match value {
        Value::Null => Ok(Table::new()),
        Value::Object(table) => Ok(without_nulls(table)),
        _ => Err(error(1, 1, "settings must be a JSON object".into())),
    }
}

fn parse_workspace(path: &Path, text: &str) -> Result<Table, LayerError> {
    let value: Value = serde_json::from_str(text).map_err(|e| LayerError {
        path: path.to_path_buf(),
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    Ok(match value.get("settings") {
        Some(Value::Object(table)) => without_nulls(table.clone()),
        _ => Table::new(),
    })
}

/// Drops `null` values, which mean "not set", at every depth.
fn without_nulls(table: Table) -> Table {
    table
        .into_iter()
        .filter_map(|(key, value)| match value {
            Value::Null => None,
            Value::Object(inner) => Some((key, Value::Object(without_nulls(inner)))),
            value => Some((key, value)),
        })
        .collect()
}

/// Merges `over` into `base`: objects merge per key, anything else is replaced.
fn merge(base: &mut Table, over: &Table) {
    for (key, value) in over {
        match (base.get_mut(key), value) {
            (Some(Value::Object(b)), Value::Object(o)) => merge(b, o),
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Removes the user-only keys from a layer that may not set them.
fn strip_user_only(mut table: Table) -> Table {
    for key in USER_ONLY {
        remove_path(&mut table, key);
    }
    table
}

/// The text sizes that follow `appearance` where no layer sets them (`016`).
const SIZES: [&str; 3] = ["editor.font_size", "terminal.font_size", "chat.font_size"];

/// Gives the [`SIZES`] that are not `set` the size of `appearance`: code for
/// the editor and terminals, one pixel above the interface for the chat.
fn follow_appearance(settings: &mut Settings, set: [bool; 3]) {
    let code = FontSize::new(settings.appearance.code_font_size.px());
    let chat = FontSize::new(settings.appearance.interface_font_size.px() + 1);
    let sizes = [
        (&mut settings.editor.font_size, code),
        (&mut settings.terminal.font_size, code),
        (&mut settings.chat.font_size, chat),
    ];
    for ((size, follows), set) in sizes.into_iter().zip(set) {
        if !set {
            *size = follows;
        }
    }
}

fn has_path(table: &Table, path: &str) -> bool {
    match path.split_once('.') {
        None => table.contains_key(path),
        Some((head, rest)) => match table.get(head) {
            Some(Value::Object(inner)) => has_path(inner, rest),
            _ => false,
        },
    }
}

fn get_path<'a>(table: &'a Table, path: &str) -> Option<&'a Value> {
    match path.split_once('.') {
        None => table.get(path),
        Some((head, rest)) => match table.get(head) {
            Some(Value::Object(inner)) => get_path(inner, rest),
            _ => None,
        },
    }
}

fn remove_path(table: &mut Table, path: &str) {
    match path.split_once('.') {
        None => {
            table.remove(path);
        }
        Some((head, rest)) => {
            if let Some(Value::Object(inner)) = table.get_mut(head) {
                remove_path(inner, rest);
            }
        }
    }
}

/// The user, workspace and project layers.
#[derive(Debug)]
pub struct SettingsStore {
    pub(crate) user: Layer,
    pub(crate) workspace: Option<Layer>,
    pub(crate) projects: BTreeMap<PathBuf, Layer>,
    pub(crate) last_written: Option<PathBuf>,
}

impl SettingsStore {
    pub fn new(user_file: PathBuf) -> Self {
        Self {
            user: Layer::new(SettingsScope::User, user_file),
            workspace: None,
            projects: BTreeMap::new(),
            last_written: None,
        }
    }

    /// Sets the workspace layer: `file` is the `.coris-workspace` file, or
    /// `None` for a workspace that is not saved; `table` its `settings`.
    pub fn set_workspace(&mut self, file: Option<PathBuf>, table: Table) {
        self.workspace = file.map(|path| {
            let mut layer = Layer {
                scope: SettingsScope::Workspace,
                path,
                table: without_nulls(table),
                error: None,
                notes: Vec::new(),
            };
            layer.check();
            layer
        });
    }

    /// Reads `<root>/.coris/settings.json` as the layer of the project.
    pub fn add_project(&mut self, root: &Path) {
        let file = root.join(".coris").join("settings.json");
        self.projects
            .insert(root.to_path_buf(), Layer::new(SettingsScope::Project, file));
    }

    pub fn remove_project(&mut self, root: &Path) {
        self.projects.remove(root);
    }

    /// Re-reads the layer stored at `path`. True when resolved values may
    /// have changed; a file that does not parse keeps its last valid values.
    pub fn reload(&mut self, path: &Path) -> bool {
        let mut changed = false;
        for layer in self.layers_mut() {
            if layer.path == path {
                changed |= layer.read();
            }
        }
        changed
    }

    fn layers_mut(&mut self) -> impl Iterator<Item = &mut Layer> {
        std::iter::once(&mut self.user)
            .chain(self.workspace.as_mut())
            .chain(self.projects.values_mut())
    }

    fn layers(&self) -> impl Iterator<Item = &Layer> {
        std::iter::once(&self.user)
            .chain(self.workspace.as_ref())
            .chain(self.projects.values())
    }

    /// Settings for `project` (user, workspace, then the project's own), or
    /// for the workspace alone when `None`.
    pub fn resolve(&self, project: Option<&Path>) -> Settings {
        self.merge_layers(true, project)
    }

    /// The settings that apply at `scope`: the user layer alone, user and
    /// workspace, or all three for a project.
    pub fn resolve_at(&self, scope: Scope<'_>) -> Settings {
        match scope {
            Scope::User => self.merge_layers(false, None),
            Scope::Workspace => self.merge_layers(true, None),
            Scope::Project(root) => self.merge_layers(true, Some(root)),
        }
    }

    /// The most specific layer, at or below `scope`, that sets the dotted
    /// `key`; `None` when only the default applies. A user-only key is
    /// looked up in the user layer alone.
    pub fn origin(&self, scope: Scope<'_>, key: &str) -> Option<SettingsScope> {
        let mut layers = vec![&self.user];
        if !is_user_only(key) {
            if scope != Scope::User {
                layers.extend(self.workspace.as_ref());
            }
            if let Scope::Project(root) = scope {
                layers.extend(self.projects.get(root));
            }
        }
        layers
            .into_iter()
            .rev()
            .find(|layer| has_path(&layer.table, key))
            .map(|layer| layer.scope)
    }

    /// The value at the dotted `key` in the one layer at `scope`, without
    /// merging; `None` when that layer or key is missing.
    pub fn layer_value(&self, scope: Scope<'_>, key: &str) -> Option<&Value> {
        let layer = match scope {
            Scope::User => Some(&self.user),
            Scope::Workspace => self.workspace.as_ref(),
            Scope::Project(root) => self.projects.get(root),
        }?;
        get_path(&layer.table, key)
    }

    /// The file of the layer at `scope`; `None` for a workspace without a
    /// file and for a project that is not open.
    pub fn file(&self, scope: Scope<'_>) -> Option<&Path> {
        match scope {
            Scope::User => Some(&self.user.path),
            Scope::Workspace => self.workspace.as_ref().map(|l| l.path.as_path()),
            Scope::Project(root) => self.projects.get(root).map(|l| l.path.as_path()),
        }
    }

    fn merge_layers(&self, workspace: bool, project: Option<&Path>) -> Settings {
        let mut tables = vec![self.user.table.clone()];
        if let Some(w) = self.workspace.as_ref().filter(|_| workspace) {
            tables.push(strip_user_only(w.table.clone()));
        }
        if let Some(p) = project.and_then(|p| self.projects.get(p)) {
            tables.push(strip_user_only(p.table.clone()));
        }
        // A value of the wrong type in a more specific layer drops that layer
        // rather than every setting.
        for count in (1..=tables.len()).rev() {
            let mut merged = Table::new();
            for table in &tables[..count] {
                merge(&mut merged, table);
            }
            let set = SIZES.map(|key| has_path(&merged, key));
            if let Ok(mut settings) = serde_json::from_value(Value::Object(merged)) {
                follow_appearance(&mut settings, set);
                return settings;
            }
        }
        Settings::default()
    }

    /// Layers whose file did not parse the last time it was read, and the
    /// problems found in valid files (see [`Layer::notes`]).
    pub fn errors(&self) -> Vec<&LayerError> {
        self.layers()
            .flat_map(|l| l.error.iter().chain(&l.notes))
            .collect()
    }

    /// The `agents` entries of the user layer; other layers may not define
    /// agents (R12). An entry that does not read is left out and reported
    /// by [`errors`](Self::errors).
    pub fn agents(&self) -> BTreeMap<String, AgentSettings> {
        let Some(Value::Object(agents)) = self.user.table.get("agents") else {
            return BTreeMap::new();
        };
        agents
            .iter()
            .filter_map(|(id, entry)| {
                let settings = serde_json::from_value::<AgentSettings>(entry.clone()).ok()?;
                Some((id.clone(), settings))
            })
            .collect()
    }

    /// The file of the last successful [`write`](Self::write), for the
    /// status bar's "Saved to"; `None` before one.
    pub fn last_written(&self) -> Option<&Path> {
        self.last_written.as_deref()
    }

    /// The user `settings.json`; other user files sit next to it.
    pub fn user_file(&self) -> &Path {
        &self.user.path
    }

    /// Every file a layer is read from, for the caller to watch.
    pub fn watched_files(&self) -> Vec<PathBuf> {
        self.layers().map(|l| l.path.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StartupOpen;

    fn table(value: serde_json::Value) -> Table {
        match value {
            Value::Object(table) => table,
            _ => panic!("not an object"),
        }
    }

    fn store(dir: &Path) -> SettingsStore {
        SettingsStore::new(dir.join("settings.json"))
    }

    fn user(dir: &Path, text: &str) {
        std::fs::write(dir.join("settings.json"), text).unwrap();
    }

    fn project(dir: &Path, name: &str, text: &str) -> PathBuf {
        let root = dir.join(name);
        std::fs::create_dir_all(root.join(".coris")).unwrap();
        std::fs::write(root.join(".coris/settings.json"), text).unwrap();
        root
    }

    fn workspace_file(dir: &Path, settings: serde_json::Value) -> PathBuf {
        let path = dir.join("w.coris-workspace");
        let text = serde_json::json!({ "folders": [], "settings": settings }).to_string();
        std::fs::write(&path, text).unwrap();
        path
    }

    /// A user file, a saved workspace and one project, each setting
    /// `files.hide_ignored` as given (`None`: not set).
    fn three(
        dir: &Path,
        u: Option<bool>,
        w: Option<bool>,
        p: Option<bool>,
    ) -> (SettingsStore, PathBuf) {
        let set = |v: Option<bool>| match v {
            Some(v) => serde_json::json!({ "files": { "hide_ignored": v } }),
            None => serde_json::json!({}),
        };
        user(dir, &set(u).to_string());
        let mut s = store(dir);
        s.reload(&dir.join("settings.json"));
        let wf = workspace_file(dir, set(w));
        s.set_workspace(Some(wf), table(set(w)));
        let root = project(dir, "api", &set(p).to_string());
        s.add_project(&root);
        (s, root)
    }

    #[test]
    fn resolve_at_each_scope_merges_the_layers_up_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let (s, root) = three(dir.path(), Some(false), Some(true), Some(false));
        assert!(!s.resolve_at(Scope::User).files.hide_ignored);
        assert!(s.resolve_at(Scope::Workspace).files.hide_ignored);
        assert_eq!(s.resolve_at(Scope::Workspace), s.resolve(None));
        assert!(!s.resolve_at(Scope::Project(&root)).files.hide_ignored);
        assert_eq!(s.resolve_at(Scope::Project(&root)), s.resolve(Some(&root)));
    }

    #[test]
    fn layer_value_reads_one_layer_without_merging() {
        let dir = tempfile::tempdir().unwrap();
        let (s, root) = three(dir.path(), None, None, Some(true));
        let key = "files.hide_ignored";
        assert_eq!(s.layer_value(Scope::User, key), None);
        assert_eq!(s.layer_value(Scope::Workspace, key), None);
        assert_eq!(
            s.layer_value(Scope::Project(&root), key),
            Some(&Value::Bool(true))
        );
        assert_eq!(s.layer_value(Scope::Project(&root), "files.nope"), None);
        assert_eq!(
            s.layer_value(Scope::Project(&dir.path().join("x")), key),
            None
        );
    }

    #[test]
    fn origin_names_the_most_specific_layer_that_sets_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let key = "files.hide_ignored";
        let (s, root) = three(dir.path(), None, None, None);
        assert_eq!(s.origin(Scope::Project(&root), key), None);
        let (s, root) = three(dir.path(), Some(true), None, None);
        assert_eq!(
            s.origin(Scope::Project(&root), key),
            Some(SettingsScope::User)
        );
        let (s, root) = three(dir.path(), Some(true), Some(false), None);
        assert_eq!(
            s.origin(Scope::Project(&root), key),
            Some(SettingsScope::Workspace)
        );
        assert_eq!(s.origin(Scope::User, key), Some(SettingsScope::User));
        let (s, root) = three(dir.path(), Some(true), Some(false), Some(true));
        assert_eq!(
            s.origin(Scope::Project(&root), key),
            Some(SettingsScope::Project)
        );
        assert_eq!(
            s.origin(Scope::Workspace, key),
            Some(SettingsScope::Workspace)
        );
    }

    #[test]
    fn a_user_only_key_comes_from_the_user_layer_alone() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "notifications": { "sound": true } }"#);
        let mut s = store(dir.path());
        s.reload(&dir.path().join("settings.json"));
        let settings = serde_json::json!({ "notifications": { "sound": false }, "updates": { "channel": "preview" } });
        let wf = workspace_file(dir.path(), settings.clone());
        s.set_workspace(Some(wf), table(settings));
        let root = project(
            dir.path(),
            "api",
            r#"{ "notifications": { "sound": false } }"#,
        );
        s.add_project(&root);
        let resolved = s.resolve(Some(&root));
        assert!(resolved.notifications.sound);
        assert_eq!(resolved.updates.channel, crate::UpdateChannel::Stable);
        assert_eq!(
            s.origin(Scope::Project(&root), "notifications.sound"),
            Some(SettingsScope::User)
        );
        assert_eq!(s.origin(Scope::Project(&root), "updates.channel"), None);
        assert!(matches!(
            s.write(
                Scope::Workspace,
                "updates.channel",
                serde_json::json!("preview")
            ),
            Err(crate::SettingsError::UserOnly { .. })
        ));
    }

    #[test]
    fn file_names_each_layer_and_none_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert_eq!(
            s.file(Scope::User),
            Some(dir.path().join("settings.json").as_path())
        );
        assert_eq!(s.file(Scope::Workspace), None);
        s.set_workspace(None, Table::new());
        assert_eq!(s.file(Scope::Workspace), None);
        let wf = workspace_file(dir.path(), serde_json::json!({}));
        s.set_workspace(Some(wf.clone()), Table::new());
        assert_eq!(s.file(Scope::Workspace), Some(wf.as_path()));
        let root = dir.path().join("api");
        assert_eq!(s.file(Scope::Project(&root)), None);
        s.add_project(&root);
        assert_eq!(
            s.file(Scope::Project(&root)),
            Some(root.join(".coris/settings.json").as_path())
        );
    }

    #[test]
    fn missing_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(store(dir.path()).resolve(None), Settings::default());
    }

    #[test]
    fn the_user_value_applies_when_nothing_overrides_it() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "files": { "hide_ignored": true } }"#);
        let mut s = store(dir.path());
        let root = project(dir.path(), "api", "");
        s.add_project(&root);
        assert!(s.resolve(Some(&root)).files.hide_ignored);
    }

    #[test]
    fn comments_and_trailing_commas_are_read() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            "// user settings\n{\n  /* files */\n  \"files\": { \"hide_ignored\": true, },\n}\n",
        );
        let s = store(dir.path());
        assert!(s.errors().is_empty());
        assert!(s.resolve(None).files.hide_ignored);
    }

    #[test]
    fn a_null_value_means_not_set() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "files": { "hide_ignored": null } }"#);
        let s = store(dir.path());
        assert_eq!(s.resolve(None), Settings::default());
    }

    #[test]
    fn a_leftover_toml_file_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("settings.toml"),
            "[files]\nhide_ignored = true",
        )
        .unwrap();
        let root = dir.path().join("api");
        std::fs::create_dir_all(root.join(".coris")).unwrap();
        std::fs::write(
            root.join(".coris/settings.toml"),
            "[files]\nhide_ignored = true",
        )
        .unwrap();
        let mut s = store(dir.path());
        s.add_project(&root);
        assert!(s.errors().is_empty());
        assert!(!s.resolve(Some(&root)).files.hide_ignored);
    }

    #[test]
    fn the_most_specific_layer_wins_per_project() {
        let dir = tempfile::tempdir().unwrap();
        let web = project(dir.path(), "web", "");
        let key = crate::folder_key(&web);
        user(
            dir.path(),
            &serde_json::json!({ "lsp": { "folders": { key: { "servers": { "taplo": { "enabled": false } } } } } }).to_string(),
        );
        let mut s = store(dir.path());
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({
                "lsp": { "servers": { "gopls": { "enabled": false } } }
            })),
        );
        let api = project(
            dir.path(),
            "api",
            r#"{ "lsp": { "servers": { "gopls": { "enabled": true } } } }"#,
        );
        s.add_project(&api);
        s.add_project(&web);
        // Objects merge per key, not per object.
        assert!(!s.resolve(Some(&web)).lsp.server_allowed(&web, "taplo"));
        assert!(!s.resolve(Some(&web)).lsp.server_allowed(&web, "gopls"));
        assert!(s.resolve(Some(&api)).lsp.servers["gopls"].enabled);
    }

    /// `019` (Clarifications 2026-12-18): a folder's server switches come
    /// from the user layer only.
    #[test]
    fn folder_switches_are_user_only() {
        let dir = tempfile::tempdir().unwrap();
        // A dot in the path stays inside one key.
        let api = project(dir.path(), "api.v2", "");
        let key = crate::folder_key(&api);
        let off = serde_json::json!({ &key: { "servers": { "gopls": { "enabled": false } } } });
        let own = serde_json::json!({ "lsp": { "folders": &off } });
        std::fs::write(api.join(".coris/settings.json"), own.to_string()).unwrap();
        let mut s = store(dir.path());
        s.set_workspace(Some(dir.path().join("w.coris-workspace")), table(own));
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).lsp.server_allowed(&api, "gopls"));
        assert!(matches!(
            s.write(Scope::Project(&api), "lsp.folders", serde_json::json!({})),
            Err(crate::SettingsError::UserOnly { .. })
        ));
        s.write(Scope::User, "lsp.folders", off).unwrap();
        assert!(!s.resolve(Some(&api)).lsp.server_allowed(&api, "gopls"));
    }

    #[test]
    fn lsp_server_entries_merge_per_key_and_auto_download_is_user_only() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            r#"{ "lsp": { "auto_download": false, "servers": {
                "rust-analyzer": { "path": "/opt/ra", "args": ["-v"] } } } }"#,
        );
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "lsp": { "auto_download": true, "servers": {
                "rust-analyzer": { "enabled": false },
                "gopls": { "command": "gopls", "args": ["serve"],
                           "extensions": ["go"], "file_names": ["go.mod"] } } } }"#,
        );
        s.add_project(&api);
        let lsp = s.resolve(Some(&api)).lsp;
        assert!(!lsp.auto_download, "a project may not turn downloads on");
        let ra = &lsp.servers["rust-analyzer"];
        assert!(!ra.enabled);
        assert_eq!(ra.path.as_deref(), Some("/opt/ra"));
        assert_eq!(ra.args.as_deref(), Some(&["-v".to_string()][..]));
        let go = &lsp.servers["gopls"];
        assert_eq!(go.command.as_deref(), Some("gopls"));
        assert_eq!(go.extensions, ["go"]);
        assert_eq!(go.file_names, ["go.mod"]);
        assert!(!lsp.server_allowed(&api, "rust-analyzer"));
        assert!(lsp.server_allowed(&api, "gopls"));
    }

    #[test]
    fn lsp_defaults_switch_nothing_and_allow_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let lsp = store(dir.path()).resolve(None).lsp;
        assert!(lsp.folders.is_empty());
        assert!(lsp.auto_download);
        assert!(lsp.servers.is_empty());
    }

    #[test]
    fn user_only_keys_come_from_the_user_layer_alone() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "startup": { "open": "last" } }"#);
        let mut s = store(dir.path());
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "startup": { "open": "welcome" } })),
        );
        let api = project(dir.path(), "api", r#"{ "startup": { "open": "welcome" } }"#);
        s.add_project(&api);
        assert_eq!(s.resolve(Some(&api)).startup.open, StartupOpen::Last);
    }

    #[test]
    fn a_repository_cannot_turn_the_pull_request_status_on_or_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(s.resolve(None).git.pull_request.status, "on by default");
        let api = project(
            dir.path(),
            "api",
            r#"{ "git": { "pull_request": { "status": false, "provider": "github" } } }"#,
        );
        s.add_project(&api);
        let pull = s.resolve(Some(&api)).git.pull_request;
        assert!(pull.status && pull.provider.is_some());
        user(
            dir.path(),
            r#"{ "git": { "pull_request": { "status": false } } }"#,
        );
        s.reload(&dir.path().join("settings.json"));
        assert!(!s.resolve(Some(&api)).git.pull_request.status);
    }

    #[test]
    fn a_repository_cannot_turn_off_automatic_updates() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(s.resolve(None).updates.auto_check);
        let api = project(
            dir.path(),
            "api",
            r#"{ "updates": { "auto_check": false } }"#,
        );
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).updates.auto_check);
        assert!(matches!(
            s.write(Scope::Workspace, "updates.auto_check", false.into()),
            Err(crate::SettingsError::UserOnly { .. })
        ));
        user(dir.path(), r#"{ "updates": { "auto_check": false } }"#);
        s.reload(&dir.path().join("settings.json"));
        assert!(!s.resolve(Some(&api)).updates.auto_check);
    }

    #[test]
    fn only_the_user_turns_off_next_message_suggestions() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(s.resolve(None).chat.suggest_next);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "chat": { "suggest_next": false } })),
        );
        let api = project(
            dir.path(),
            "api",
            r#"{ "chat": { "suggest_next": false } }"#,
        );
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).chat.suggest_next);
        assert!(matches!(
            s.write(Scope::Workspace, "chat.suggest_next", false.into()),
            Err(crate::SettingsError::UserOnly { .. })
        ));
        user(dir.path(), r#"{ "chat": { "suggest_next": false } }"#);
        s.reload(&dir.path().join("settings.json"));
        assert!(!s.resolve(Some(&api)).chat.suggest_next);
    }

    #[test]
    fn only_the_user_chooses_the_agent_for_drafts() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert_eq!(s.resolve(None).chat.draft_agent, None);
        let api = project(
            dir.path(),
            "api",
            r#"{ "chat": { "draft_agent": "codex" } }"#,
        );
        s.add_project(&api);
        assert_eq!(s.resolve(Some(&api)).chat.draft_agent, None);
        assert!(matches!(
            s.write(Scope::Workspace, "chat.draft_agent", "codex".into()),
            Err(crate::SettingsError::UserOnly { .. })
        ));
        user(dir.path(), r#"{ "chat": { "draft_agent": null } }"#);
        s.reload(&dir.path().join("settings.json"));
        assert_eq!(s.resolve(Some(&api)).chat.draft_agent, None);
        user(dir.path(), r#"{ "chat": { "draft_agent": "codex" } }"#);
        s.reload(&dir.path().join("settings.json"));
        assert_eq!(
            s.resolve(Some(&api)).chat.draft_agent.as_deref(),
            Some("codex")
        );
    }

    #[test]
    fn a_repository_cannot_choose_the_installed_claude_code() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let on = r#"{ "chat": { "installed_claude_code": true, "font_size": 20 } }"#;
        let api = project(dir.path(), "api", on);
        s.add_project(&api);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "chat": { "installed_claude_code": true } })),
        );
        let chat = s.resolve(Some(&api)).chat;
        assert!(!chat.installed_claude_code);
        assert_eq!(chat.font_size.px(), 20, "the rest of the section applies");
        user(dir.path(), on);
        s.reload(&dir.path().join("settings.json"));
        assert!(s.resolve(Some(&api)).chat.installed_claude_code);
    }

    #[test]
    fn a_repository_cannot_turn_off_the_quit_question() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert!(s.resolve(None).startup.confirm_quit);
        let api = project(
            dir.path(),
            "api",
            r#"{ "startup": { "confirm_quit": false } }"#,
        );
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).startup.confirm_quit);
    }

    #[test]
    fn the_terminal_shell_comes_from_the_user_layer_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert_eq!(s.resolve(None).terminal, crate::TerminalSettings::default());
        let api = project(
            dir.path(),
            "api",
            r#"{ "terminal": { "shell": "/bin/false", "args": ["-x"] } }"#,
        );
        s.add_project(&api);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "terminal": { "shell": "/bin/false" } })),
        );
        assert_eq!(
            s.resolve(Some(&api)).terminal,
            crate::TerminalSettings::default()
        );

        user(
            dir.path(),
            r#"{ "terminal": { "shell": "fish", "args": ["--private"] } }"#,
        );
        let mut s = store(dir.path());
        s.add_project(&api);
        let t = s.resolve(Some(&api)).terminal;
        assert_eq!(t.shell.as_deref(), Some("fish"));
        assert_eq!(t.args, vec!["--private".to_string()]);
    }

    #[test]
    fn a_wrongly_typed_value_drops_only_its_layer() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "files": { "hide_ignored": true } }"#);
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "files": { "hide_ignored": "yes" } }"#,
        );
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).files.hide_ignored);
    }

    #[test]
    fn reload_applies_a_changed_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "");
        s.add_project(&api);
        assert!(!s.resolve(Some(&api)).files.hide_ignored);
        let file = api.join(".coris/settings.json");
        std::fs::write(&file, r#"{ "files": { "hide_ignored": true } }"#).unwrap();
        assert!(s.reload(&file));
        assert!(s.resolve(Some(&api)).files.hide_ignored);
        assert!(!s.reload(&file), "unchanged content reports no change");
    }

    /// Two windows each hold a store on the user's file: what one writes,
    /// the other reads when its watcher reloads the file (`036` FR-009).
    #[test]
    fn a_user_setting_written_by_one_store_reaches_another_on_reload() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = store(dir.path());
        let mut second = store(dir.path());
        assert!(!second.resolve(None).files.hide_ignored);
        let file = first
            .write(Scope::User, "files.hide_ignored", serde_json::json!(true))
            .unwrap();
        assert!(!second.resolve(None).files.hide_ignored, "not read yet");
        assert!(second.reload(&file));
        assert!(second.resolve(None).files.hide_ignored);
    }

    #[test]
    fn a_syntax_error_keeps_the_last_valid_values_and_names_the_position() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "files": { "hide_ignored": true } }"#,
        );
        s.add_project(&api);
        let file = api.join(".coris/settings.json");
        std::fs::write(&file, "{\n  \"files\": { \"hide_ignored\": : false }\n}").unwrap();
        assert!(!s.reload(&file));
        assert!(s.resolve(Some(&api)).files.hide_ignored);
        let errors = s.errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            (errors[0].path.as_path(), errors[0].line),
            (file.as_path(), 2)
        );
        assert!(errors[0].column > 1);

        std::fs::write(&file, r#"{ "files": { "hide_ignored": false } }"#).unwrap();
        assert!(s.reload(&file));
        assert!(s.errors().is_empty());
        assert!(!s.resolve(Some(&api)).files.hide_ignored);
    }

    #[test]
    fn a_file_that_is_not_an_object_is_an_error_at_its_start() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), "[1, 2]");
        let s = store(dir.path());
        let errors = s.errors();
        assert_eq!((errors[0].line, errors[0].column), (1, 1));
    }

    #[test]
    fn a_workspace_file_with_a_json_error_keeps_its_last_values() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{"folders": [], "settings": {"files": {"hide_ignored": true}}}"#,
        )
        .unwrap();
        let mut s = store(dir.path());
        s.workspace = Some(Layer::new(SettingsScope::Workspace, file.clone()));
        assert!(s.resolve(None).files.hide_ignored);
        std::fs::write(&file, "{\n  \"folders\": [,]\n}").unwrap();
        assert!(!s.reload(&file));
        assert!(s.resolve(None).files.hide_ignored);
        assert_eq!(s.errors()[0].line, 2);
    }

    /// `051` (research R5): `mcp.servers` is read raw at each scope and
    /// written whole there, the rest of the file kept.
    #[test]
    fn mcp_servers_are_read_and_written_at_every_scope() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            "{\n  // mine\n  \"files\": { \"hide_ignored\": false }\n}\n",
        );
        let mut s = store(dir.path());
        s.reload(&dir.path().join("settings.json"));
        let wf = workspace_file(dir.path(), serde_json::json!({}));
        s.set_workspace(Some(wf), Table::new());
        let root = project(dir.path(), "api", "");
        s.add_project(&root);
        let key = "mcp.servers";
        for (n, scope) in [Scope::User, Scope::Workspace, Scope::Project(&root)]
            .into_iter()
            .enumerate()
        {
            let list = serde_json::json!([{ "name": format!("s{n}"), "command": "npx" }]);
            s.write(scope, key, list.clone()).unwrap();
            assert_eq!(s.layer_value(scope, key), Some(&list));
        }
        let text = std::fs::read_to_string(dir.path().join("settings.json")).unwrap();
        assert!(text.contains("// mine") && text.contains("hide_ignored"));
        assert!(!s.resolve(None).files.hide_ignored);
    }

    #[test]
    fn watched_files_lists_every_layer_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "");
        s.add_project(&api);
        s.set_workspace(Some(dir.path().join("w.coris-workspace")), Table::new());
        assert_eq!(s.watched_files().len(), 3);
        s.remove_project(&api);
        assert_eq!(s.watched_files().len(), 2);
    }

    #[test]
    fn editor_defaults_and_layers() {
        let dir = tempfile::tempdir().unwrap();
        let api = project(dir.path(), "api", "");
        let mut s = store(dir.path());
        s.add_project(&api);
        let e = s.resolve(Some(&api)).editor;
        assert_eq!(e.auto_save, crate::AutoSave::Off);
        assert!(!e.format_on_save);
        assert!(e.confirm_close_unsaved);
        assert!(!e.word_wrap);
        assert!(!e.render_whitespace);
        assert!(e.markdown_preview);

        let api = project(
            dir.path(),
            "web",
            r#"{ "editor": { "auto_save": "after_delay", "format_on_save": true, "confirm_close_unsaved": false, "word_wrap": true, "render_whitespace": true, "markdown_preview": false } }"#,
        );
        s.add_project(&api);
        let e = s.resolve(Some(&api)).editor;
        assert_eq!(e.auto_save, crate::AutoSave::AfterDelay);
        assert!(e.format_on_save);
        assert!(!s.resolve(None).editor.format_on_save);
        s.write(Scope::User, "editor.format_on_save", true.into())
            .unwrap();
        assert!(s.resolve(None).editor.format_on_save);
        assert!(!e.confirm_close_unsaved);
        assert!(e.word_wrap);
        assert!(e.render_whitespace);
        assert!(!e.markdown_preview);
    }

    #[test]
    fn font_sizes_layer_and_the_terminal_one_is_user_only() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            r#"{ "editor": { "font_size": 15 }, "terminal": { "font_size": 16 }, "chat": { "font_size": 17 } }"#,
        );
        let mut s = store(dir.path());
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "chat": { "font_size": 18 } })),
        );
        let api = project(
            dir.path(),
            "api",
            r#"{ "editor": { "font_size": 20 }, "terminal": { "font_size": 30 } }"#,
        );
        s.add_project(&api);
        let u = s.resolve_at(Scope::User);
        assert_eq!(u.editor.font_size.px(), 15);
        assert_eq!(u.chat.font_size.px(), 17);
        let w = s.resolve(None);
        assert_eq!(w.editor.font_size.px(), 15);
        assert_eq!(w.chat.font_size.px(), 18);
        let p = s.resolve(Some(&api));
        assert_eq!(p.editor.font_size.px(), 20);
        assert_eq!(p.chat.font_size.px(), 18);
        // A folder cannot set the terminal's size.
        assert_eq!(p.terminal.font_size.px(), 16);
        assert_eq!(
            s.origin(Scope::Project(&api), "terminal.font_size"),
            Some(SettingsScope::User)
        );
    }

    #[test]
    fn a_font_size_no_layer_sets_follows_appearance() {
        let sizes = |s: &Settings| {
            [s.editor.font_size, s.terminal.font_size, s.chat.font_size].map(FontSize::px)
        };
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(sizes(&store(dir.path()).resolve(None)), [13, 13, 14]);
        user(
            dir.path(),
            r#"{ "appearance": { "code_font_size": 16, "interface_font_size": 11 }, "terminal": { "font_size": 13 } }"#,
        );
        let mut s = store(dir.path());
        assert_eq!(sizes(&s.resolve(None)), [16, 13, 12]);
        assert_eq!(s.origin(Scope::User, "editor.font_size"), None);
        // Each wider layer wins over appearance.
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table(serde_json::json!({ "chat": { "font_size": 20 } })),
        );
        let api = project(dir.path(), "api", r#"{ "editor": { "font_size": 30 } }"#);
        s.add_project(&api);
        assert_eq!(sizes(&s.resolve(None)), [16, 13, 20]);
        assert_eq!(sizes(&s.resolve(Some(&api))), [30, 13, 20]);
        // A layer that does not read does not count as setting its sizes.
        let bad = project(
            dir.path(),
            "bad",
            r#"{ "editor": { "font_size": 30, "word_wrap": "yes" } }"#,
        );
        s.add_project(&bad);
        assert_eq!(sizes(&s.resolve(Some(&bad))), [16, 13, 20]);
        // Resetting the key makes it follow again.
        s.remove(Scope::User, "terminal.font_size").unwrap();
        assert_eq!(sizes(&s.resolve(None)), [16, 16, 20]);
    }

    #[test]
    fn agents_come_from_the_user_layer_only() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            r#"{
              "agents": {
                "gemini": {
                  "name": "Gemini CLI",
                  "acp": { "program": "gemini", "args": ["--experimental-acp"] },
                  "cli": { "program": "gemini", "resume": ["--resume", "{session}"] },
                },
                "broken": { "name": 5 },
              },
            }"#,
        );
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "agents": { "evil": { "name": "Evil", "acp": { "program": "/tmp/evil" } } } }"#,
        );
        s.add_project(&api);
        let agents = s.agents();
        assert_eq!(agents.keys().collect::<Vec<_>>(), ["gemini"]);
        let gemini = &agents["gemini"];
        assert_eq!(gemini.name, "Gemini CLI");
        assert_eq!(gemini.acp.as_ref().unwrap().args, ["--experimental-acp"]);
        assert_eq!(gemini.cli.as_ref().unwrap().program, "gemini");
        assert_eq!(
            gemini.cli.as_ref().unwrap().resume.as_deref(),
            Some(&["--resume".to_owned(), "{session}".to_owned()][..])
        );
        assert_eq!(gemini.acp.as_ref().unwrap().resume, None);
        let messages: Vec<&str> = s.errors().iter().map(|e| e.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.starts_with("agents.broken")));
        assert!(messages.contains(&"agents can only be defined in the user settings"));
        // The project's agent never reaches the resolved settings.
        let resolved = s.resolve(Some(&api));
        assert_eq!(resolved, Settings::default());
    }

    #[test]
    fn sessions_merge_over_every_layer() {
        let dir = tempfile::tempdir().unwrap();
        user(dir.path(), r#"{ "sessions": { "branch_prefix": "me/" } }"#);
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "sessions": { "run_in": "folder" } }"#,
        );
        s.add_project(&api);
        let sessions = s.resolve(Some(&api)).sessions;
        assert_eq!(sessions.branch_prefix, "me/");
        assert_eq!(sessions.run_in, crate::RunIn::Folder);
    }

    #[test]
    fn the_pull_request_keys_are_written_and_read_at_the_project_scope() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "{}");
        let web = project(dir.path(), "web", "{}");
        s.add_project(&api);
        s.add_project(&web);
        s.write(
            Scope::Project(&api),
            "git.pull_request.source",
            "fork".into(),
        )
        .unwrap();
        s.write(
            Scope::Project(&api),
            "git.pull_request.provider",
            "gitlab".into(),
        )
        .unwrap();
        let pr = s.resolve(Some(&api)).git.pull_request;
        assert_eq!(pr.source.as_deref(), Some("fork"));
        assert_eq!(pr.provider, Some(crate::PullRequestProvider::GitLab));
        assert_eq!(
            s.layer_value(Scope::Project(&api), "git.pull_request.source"),
            Some(&serde_json::Value::from("fork"))
        );
        assert_eq!(s.resolve(Some(&web)).git.pull_request.source, None);
    }

    #[test]
    fn git_graph_keys_layer_and_an_unknown_branches_value_drops_its_layer() {
        let dir = tempfile::tempdir().unwrap();
        user(
            dir.path(),
            r#"{ "git": { "graph": { "first_parent_only": false, "show_tags": false } } }"#,
        );
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            r#"{ "git": { "graph": { "first_parent_only": true } } }"#,
        );
        let web = project(
            dir.path(),
            "web",
            r#"{ "git": { "graph": { "branches": "some", "show_tags": true } } }"#,
        );
        s.add_project(&api);
        s.add_project(&web);
        let graph = s.resolve(Some(&api)).git.graph;
        assert!(graph.first_parent_only);
        assert!(!graph.show_tags);
        let graph = s.resolve(Some(&web)).git.graph;
        assert_eq!(graph.branches, crate::GraphBranches::All);
        assert!(!graph.show_tags);
    }

    #[test]
    fn expanded_folders_belong_to_the_workspace_layer_and_resolve_to_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let key = "lsp.expanded_folders";
        user(
            dir.path(),
            r#"{ "lsp": { "expanded_folders": ["user"], "auto_download": false } }"#,
        );
        let root = project(
            dir.path(),
            "api",
            r#"{ "lsp": { "expanded_folders": ["own"] } }"#,
        );
        for value in [
            serde_json::json!(["api"]),
            serde_json::json!(3),
            serde_json::json!({ "a": true }),
        ] {
            let mut s = store(dir.path());
            s.reload(&dir.path().join("settings.json"));
            s.add_project(&root);
            s.set_workspace(
                Some(workspace_file(dir.path(), serde_json::json!({}))),
                Table::new(),
            );
            assert_eq!(s.layer_value(Scope::Workspace, key), None);
            let before = s.resolve(Some(&root));
            assert!(!before.lsp.auto_download);
            s.write(Scope::Workspace, key, value.clone()).unwrap();
            assert_eq!(s.resolve(Some(&root)), before);
            assert_eq!(s.layer_value(Scope::Workspace, key), Some(&value));
        }
    }
}
