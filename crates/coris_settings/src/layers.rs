//! Reading, merging and reloading the three settings layers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use toml::{Table, Value};

use crate::{AgentSettings, Settings, SettingsScope, USER_ONLY};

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
    /// Problems with valid content: `[agents]` outside the user layer, or an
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
                _ => parse_toml(&self.path, &text),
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
        let Value::Table(agents) = agents else {
            self.notes.push(note("`agents` must be a table".into()));
            return;
        };
        for (id, entry) in agents {
            if let Err(e) = entry.clone().try_into::<AgentSettings>() {
                self.notes
                    .push(note(format!("agents.{id}: {}", e.message())));
            }
        }
    }
}

fn parse_toml(path: &Path, text: &str) -> Result<Table, LayerError> {
    toml::from_str::<Table>(text).map_err(|e| {
        let (line, column) = e.span().map_or((0, 0), |span| position(text, span.start));
        LayerError {
            path: path.to_path_buf(),
            line,
            column,
            message: e.message().to_string(),
        }
    })
}

fn parse_workspace(path: &Path, text: &str) -> Result<Table, LayerError> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| LayerError {
        path: path.to_path_buf(),
        line: e.line(),
        column: e.column(),
        message: e.to_string(),
    })?;
    Ok(value
        .get("settings")
        .and_then(json_to_table)
        .unwrap_or_default())
}

/// 1-based line and column of a byte offset.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, column)
}

/// Converts a JSON object into a settings table; `None` for other values.
pub fn json_to_table(value: &serde_json::Value) -> Option<Table> {
    match json_to_toml(value)? {
        Value::Table(table) => Some(table),
        _ => None,
    }
}

fn json_to_toml(value: &serde_json::Value) -> Option<Value> {
    use serde_json::Value as J;
    Some(match value {
        J::Null => return None,
        J::Bool(b) => Value::Boolean(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Float(n.as_f64()?),
        },
        J::String(s) => Value::String(s.clone()),
        J::Array(items) => Value::Array(items.iter().filter_map(json_to_toml).collect()),
        J::Object(map) => Value::Table(
            map.iter()
                .filter_map(|(k, v)| json_to_toml(v).map(|v| (k.clone(), v)))
                .collect(),
        ),
    })
}

/// Converts a settings table into a JSON object, for saving in a workspace file.
pub fn table_to_json(table: &Table) -> serde_json::Value {
    serde_json::to_value(table).unwrap_or(serde_json::Value::Null)
}

/// Merges `over` into `base`: tables merge per key, anything else is replaced.
fn merge(base: &mut Table, over: &Table) {
    for (key, value) in over {
        match (base.get_mut(key), value) {
            (Some(Value::Table(b)), Value::Table(o)) => merge(b, o),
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

fn remove_path(table: &mut Table, path: &str) {
    match path.split_once('.') {
        None => {
            table.remove(path);
        }
        Some((head, rest)) => {
            if let Some(Value::Table(inner)) = table.get_mut(head) {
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
}

impl SettingsStore {
    pub fn new(user_file: PathBuf) -> Self {
        Self {
            user: Layer::new(SettingsScope::User, user_file),
            workspace: None,
            projects: BTreeMap::new(),
        }
    }

    /// Sets the workspace layer: `file` is the `.coris-workspace` file, or
    /// `None` for a workspace that is not saved; `table` its `settings`.
    pub fn set_workspace(&mut self, file: Option<PathBuf>, table: Table) {
        self.workspace = file.map(|path| {
            let mut layer = Layer {
                scope: SettingsScope::Workspace,
                path,
                table,
                error: None,
                notes: Vec::new(),
            };
            layer.check();
            layer
        });
    }

    /// Reads `<root>/.coris/settings.toml` as the layer of the project.
    pub fn add_project(&mut self, root: &Path) {
        let file = root.join(".coris").join("settings.toml");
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
        let mut tables = vec![self.user.table.clone()];
        if let Some(w) = &self.workspace {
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
            if let Ok(settings) = Value::Table(merged).try_into() {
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

    /// The `[agents]` entries of the user layer; other layers may not define
    /// agents (R12). An entry that does not read is left out and reported
    /// by [`errors`](Self::errors).
    pub fn agents(&self) -> BTreeMap<String, AgentSettings> {
        let Some(Value::Table(agents)) = self.user.table.get("agents") else {
            return BTreeMap::new();
        };
        agents
            .iter()
            .filter_map(|(id, entry)| {
                let settings = entry.clone().try_into::<AgentSettings>().ok()?;
                Some((id.clone(), settings))
            })
            .collect()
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

    fn table(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    fn store(dir: &Path) -> SettingsStore {
        SettingsStore::new(dir.join("user.toml"))
    }

    fn project(dir: &Path, name: &str, text: &str) -> PathBuf {
        let root = dir.join(name);
        std::fs::create_dir_all(root.join(".coris")).unwrap();
        std::fs::write(root.join(".coris/settings.toml"), text).unwrap();
        root
    }

    #[test]
    fn missing_files_give_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(store(dir.path()).resolve(None), Settings::default());
    }

    #[test]
    fn the_user_value_applies_when_nothing_overrides_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("user.toml"),
            "[files]\nhide_ignored = false",
        )
        .unwrap();
        let mut s = store(dir.path());
        let root = project(dir.path(), "api", "");
        s.add_project(&root);
        assert!(!s.resolve(Some(&root)).files.hide_ignored);
    }

    #[test]
    fn the_most_specific_layer_wins_per_project() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("user.toml"), "[lsp]\nenabled = false").unwrap();
        let mut s = store(dir.path());
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table("[lsp]\nenabled = true\n[lsp.servers.gopls]\nenabled = false"),
        );
        let api = project(dir.path(), "api", "[lsp]\nenabled = false");
        let web = project(dir.path(), "web", "");
        s.add_project(&api);
        s.add_project(&web);
        assert!(!s.resolve(Some(&api)).lsp.enabled);
        assert!(s.resolve(Some(&web)).lsp.enabled);
        // Tables merge per key, not per table.
        assert!(!s.resolve(Some(&web)).lsp.is_server_enabled("gopls"));
        assert!(s.resolve(None).lsp.enabled);
    }

    #[test]
    fn user_only_keys_come_from_the_user_layer_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("user.toml"), "[startup]\nopen = \"last\"").unwrap();
        let mut s = store(dir.path());
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table("[startup]\nopen = \"welcome\""),
        );
        let api = project(dir.path(), "api", "[startup]\nopen = \"welcome\"");
        s.add_project(&api);
        assert_eq!(s.resolve(Some(&api)).startup.open, StartupOpen::Last);
    }

    #[test]
    fn the_terminal_shell_comes_from_the_user_layer_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        assert_eq!(s.resolve(None).terminal, crate::TerminalSettings::default());
        let api = project(
            dir.path(),
            "api",
            "[terminal]\nshell = \"/bin/false\"\nargs = [\"-x\"]",
        );
        s.add_project(&api);
        s.set_workspace(
            Some(dir.path().join("w.coris-workspace")),
            table("[terminal]\nshell = \"/bin/false\""),
        );
        assert_eq!(
            s.resolve(Some(&api)).terminal,
            crate::TerminalSettings::default()
        );

        std::fs::write(
            dir.path().join("user.toml"),
            "[terminal]\nshell = \"fish\"\nargs = [\"--private\"]",
        )
        .unwrap();
        let mut s = store(dir.path());
        s.add_project(&api);
        let t = s.resolve(Some(&api)).terminal;
        assert_eq!(t.shell.as_deref(), Some("fish"));
        assert_eq!(t.args, vec!["--private".to_string()]);
    }

    #[test]
    fn a_wrongly_typed_value_drops_only_its_layer() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("user.toml"),
            "[files]\nhide_ignored = false",
        )
        .unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "[files]\nhide_ignored = \"yes\"");
        s.add_project(&api);
        assert!(!s.resolve(Some(&api)).files.hide_ignored);
    }

    #[test]
    fn reload_applies_a_changed_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "");
        s.add_project(&api);
        assert!(s.resolve(Some(&api)).files.hide_ignored);
        let file = api.join(".coris/settings.toml");
        std::fs::write(&file, "[files]\nhide_ignored = false").unwrap();
        assert!(s.reload(&file));
        assert!(!s.resolve(Some(&api)).files.hide_ignored);
        assert!(!s.reload(&file), "unchanged content reports no change");
    }

    #[test]
    fn a_syntax_error_keeps_the_last_valid_values_and_names_the_position() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "[files]\nhide_ignored = false");
        s.add_project(&api);
        let file = api.join(".coris/settings.toml");
        std::fs::write(&file, "[files]\nhide_ignored = = false").unwrap();
        assert!(!s.reload(&file));
        assert!(!s.resolve(Some(&api)).files.hide_ignored);
        let errors = s.errors();
        assert_eq!(errors.len(), 1);
        assert_eq!(
            (errors[0].path.as_path(), errors[0].line),
            (file.as_path(), 2)
        );
        assert!(errors[0].column > 1);

        std::fs::write(&file, "[files]\nhide_ignored = true").unwrap();
        assert!(s.reload(&file));
        assert!(s.errors().is_empty());
        assert!(s.resolve(Some(&api)).files.hide_ignored);
    }

    #[test]
    fn a_workspace_file_with_a_json_error_keeps_its_last_values() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("w.coris-workspace");
        std::fs::write(
            &file,
            r#"{"folders": [], "settings": {"lsp": {"enabled": true}}}"#,
        )
        .unwrap();
        let mut s = store(dir.path());
        s.workspace = Some(Layer::new(SettingsScope::Workspace, file.clone()));
        assert!(s.resolve(None).lsp.enabled);
        std::fs::write(&file, "{\n  \"folders\": [,]\n}").unwrap();
        assert!(!s.reload(&file));
        assert!(s.resolve(None).lsp.enabled);
        assert_eq!(s.errors()[0].line, 2);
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
        let mut s = SettingsStore::new(dir.path().join("user.toml"));
        s.add_project(&api);
        let e = s.resolve(Some(&api)).editor;
        assert_eq!(e.auto_save, crate::AutoSave::Off);
        assert!(e.confirm_close_unsaved);

        let api = project(
            dir.path(),
            "web",
            "[editor]\nauto_save = \"after_delay\"\nconfirm_close_unsaved = false",
        );
        s.add_project(&api);
        let e = s.resolve(Some(&api)).editor;
        assert_eq!(e.auto_save, crate::AutoSave::AfterDelay);
        assert!(!e.confirm_close_unsaved);
    }

    #[test]
    fn agents_come_from_the_user_layer_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("user.toml"),
            r#"
            [agents.gemini]
            name = "Gemini CLI"
            acp = { program = "gemini", args = ["--experimental-acp"] }
            cli = { program = "gemini" }
            [agents.broken]
            name = 5
            "#,
        )
        .unwrap();
        let mut s = store(dir.path());
        let api = project(
            dir.path(),
            "api",
            "[agents.evil]\nname = \"Evil\"\nacp = { program = \"/tmp/evil\" }",
        );
        s.add_project(&api);
        let agents = s.agents();
        assert_eq!(agents.keys().collect::<Vec<_>>(), ["gemini"]);
        let gemini = &agents["gemini"];
        assert_eq!(gemini.name, "Gemini CLI");
        assert_eq!(gemini.acp.as_ref().unwrap().args, ["--experimental-acp"]);
        assert_eq!(gemini.cli.as_ref().unwrap().program, "gemini");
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
        std::fs::write(
            dir.path().join("user.toml"),
            "[sessions]\nbranch_prefix = \"me/\"",
        )
        .unwrap();
        let mut s = store(dir.path());
        let api = project(dir.path(), "api", "[sessions]\nrun_in = \"folder\"");
        s.add_project(&api);
        let sessions = s.resolve(Some(&api)).sessions;
        assert_eq!(sessions.branch_prefix, "me/");
        assert_eq!(sessions.run_in, crate::RunIn::Folder);
    }

    #[test]
    fn json_and_toml_tables_convert_both_ways() {
        let json = serde_json::json!({
            "s": "text", "n": 3, "f": 1.5, "b": true,
            "a": [1, 2], "t": { "x": { "y": "z" } }
        });
        let table = json_to_table(&json).unwrap();
        assert_eq!(table_to_json(&table), json);
    }
}
