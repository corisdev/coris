//! Which language servers exist and which files they serve (research R5,
//! data-model.md `ServerDef`).

use std::collections::BTreeMap;
use std::path::Path;

use coris_settings::LspSettings;

/// A server Coris knows how to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltIn {
    RustAnalyzer,
    Taplo,
}

/// How a server is started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// Found, or downloaded, by [`crate::install`]; `path` and `args` from
    /// `lsp.servers.<name>` override the lookup and the default arguments.
    BuiltIn {
        kind: BuiltIn,
        path: Option<String>,
        args: Vec<String>,
    },
    /// Declared in settings; never downloaded.
    Declared { command: String, args: Vec<String> },
}

/// One server: its settings name, the files it serves and how to start it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerDef {
    pub name: String,
    pub extensions: Vec<String>,
    pub file_names: Vec<String>,
    pub program: Program,
    /// The label Settings and the status bar menu show (`Rust`).
    pub language: String,
    /// `languageId` in `didOpen`.
    pub language_id: String,
}

impl ServerDef {
    pub fn serves(&self, path: &Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if self.file_names.iter().any(|f| f == name) {
            return true;
        }
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| self.extensions.iter().any(|e| e == ext))
    }

    pub fn is_declared(&self) -> bool {
        matches!(self.program, Program::Declared { .. })
    }

    /// The program and arguments as the warning dialog names them.
    pub fn command_line(&self) -> String {
        let (program, args) = match &self.program {
            Program::BuiltIn { kind, path, args } => {
                (path.clone().unwrap_or_else(|| kind.name().into()), args)
            }
            Program::Declared { command, args } => (command.clone(), args),
        };
        std::iter::once(program)
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl BuiltIn {
    pub const ALL: [BuiltIn; 2] = [BuiltIn::RustAnalyzer, BuiltIn::Taplo];

    pub fn name(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::Taplo => "taplo",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }

    /// Arguments that start the server on stdio.
    pub fn default_args(self) -> Vec<String> {
        match self {
            Self::RustAnalyzer => Vec::new(),
            Self::Taplo => vec!["lsp".into(), "stdio".into()],
        }
    }

    fn def(self, path: Option<String>, args: Option<Vec<String>>) -> ServerDef {
        let (extensions, language, language_id) = match self {
            Self::RustAnalyzer => (["rs"], "Rust", "rust"),
            Self::Taplo => (["toml"], "TOML", "toml"),
        };
        ServerDef {
            name: self.name().into(),
            extensions: extensions.iter().map(|e| e.to_string()).collect(),
            file_names: Vec::new(),
            program: Program::BuiltIn {
                kind: self,
                path,
                args: args.unwrap_or_else(|| self.default_args()),
            },
            language: language.into(),
            language_id: language_id.into(),
        }
    }
}

/// Every server the settings define: declared servers first (they answer
/// first, US7 s7), then the built-ins with their overrides. An entry with
/// no `command` that names no built-in is left out and named in the second
/// list.
pub fn definitions(settings: &LspSettings) -> (Vec<ServerDef>, Vec<String>) {
    let mut defs = Vec::new();
    let mut unknown = Vec::new();
    for (name, entry) in &settings.servers {
        if let Some(command) = entry.command.as_ref().filter(|c| !c.trim().is_empty()) {
            defs.push(ServerDef {
                name: name.clone(),
                extensions: entry
                    .extensions
                    .iter()
                    .map(|e| e.trim_start_matches('.').to_owned())
                    .collect(),
                file_names: entry.file_names.clone(),
                program: Program::Declared {
                    command: command.clone(),
                    args: entry.args.clone().unwrap_or_default(),
                },
                language: name.clone(),
                language_id: entry
                    .extensions
                    .first()
                    .map(|e| e.trim_start_matches('.').to_owned())
                    .unwrap_or_else(|| name.clone()),
            });
        } else if BuiltIn::from_name(name).is_none() {
            unknown.push(name.clone());
        }
    }
    for kind in BuiltIn::ALL {
        let entry = settings.servers.get(kind.name());
        let path = entry.and_then(|e| e.path.clone()).filter(|p| !p.is_empty());
        let args = entry.and_then(|e| e.args.clone());
        defs.push(kind.def(path, args));
    }
    (defs, unknown)
}

/// The servers among `defs` that serve `path`, in answering order.
pub fn servers_for<'a>(defs: &'a [ServerDef], path: &Path) -> Vec<&'a ServerDef> {
    defs.iter().filter(|d| d.serves(path)).collect()
}

/// Directories never looked into when finding a folder's languages.
const SKIPPED: &[&str] = &["target", "node_modules", "dist", "build", "vendor"];
/// Entries looked at, at most, when finding a folder's languages.
const SCAN_LIMIT: usize = 5_000;

/// How many files of `folder` each of `defs` serves, looking at no more
/// than a few thousand entries and skipping hidden and build folders. A
/// server with no file is left out: it is not one the folder would run.
pub fn languages(folder: &Path, defs: &[ServerDef]) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    let mut stack = vec![folder.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > SCAN_LIMIT {
                return counts;
            }
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            match entry.file_type() {
                Ok(t) if t.is_dir() => {
                    if !name.starts_with('.') && !SKIPPED.contains(&name.as_ref()) {
                        stack.push(path);
                    }
                }
                Ok(t) if t.is_file() => {
                    for def in defs.iter().filter(|d| d.serves(&path)) {
                        *counts.entry(def.name.clone()).or_insert(0) += 1;
                    }
                }
                _ => {}
            }
        }
    }
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use coris_settings::LspServerSettings;

    fn declared(command: &str, extensions: &[&str]) -> LspServerSettings {
        LspServerSettings {
            command: Some(command.into()),
            extensions: extensions.iter().map(|e| e.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn built_ins_serve_rust_and_toml() {
        let (defs, unknown) = definitions(&LspSettings::default());
        assert!(unknown.is_empty());
        let names: Vec<_> = servers_for(&defs, Path::new("/a/src/main.rs"))
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(names, ["rust-analyzer"]);
        let names: Vec<_> = servers_for(&defs, Path::new("/a/Cargo.toml"))
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(names, ["taplo"]);
        assert!(servers_for(&defs, Path::new("/a/README.md")).is_empty());
        assert_eq!(defs[1].command_line(), "taplo lsp stdio");
    }

    #[test]
    fn declared_servers_come_first_and_override_paths_apply() {
        let mut settings = LspSettings::default();
        settings
            .servers
            .insert("ra-nightly".into(), declared("ra", &[".rs"]));
        settings.servers.insert(
            "rust-analyzer".into(),
            LspServerSettings {
                path: Some("/opt/ra".into()),
                args: Some(vec!["-v".into()]),
                ..Default::default()
            },
        );
        settings
            .servers
            .insert("mystery".into(), LspServerSettings::default());
        let (defs, unknown) = definitions(&settings);
        assert_eq!(unknown, ["mystery"]);
        let names: Vec<_> = servers_for(&defs, Path::new("x.rs"))
            .iter()
            .map(|d| d.name.as_str())
            .collect();
        assert_eq!(names, ["ra-nightly", "rust-analyzer"]);
        assert!(defs[0].is_declared());
        let ra = defs.iter().find(|d| d.name == "rust-analyzer").unwrap();
        assert_eq!(ra.command_line(), "/opt/ra -v");
    }

    #[test]
    fn declared_servers_match_file_names() {
        let mut settings = LspSettings::default();
        let mut go = declared("gopls", &["go"]);
        go.file_names = vec!["go.mod".into()];
        settings.servers.insert("gopls".into(), go);
        let (defs, _) = definitions(&settings);
        assert_eq!(servers_for(&defs, Path::new("/w/go.mod"))[0].name, "gopls");
        assert_eq!(servers_for(&defs, Path::new("/w/main.go"))[0].name, "gopls");
        assert_eq!(defs[0].language_id, "go");
    }

    #[test]
    fn languages_counts_served_files_and_skips_build_folders() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        std::fs::write(root.join("src/lib.rs"), "").unwrap();
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        std::fs::write(root.join("target/debug/x.rs"), "").unwrap();
        std::fs::write(root.join(".git/y.rs"), "").unwrap();
        let (defs, _) = definitions(&LspSettings::default());
        let counts = languages(root, &defs);
        assert_eq!(counts.get("rust-analyzer"), Some(&2));
        assert_eq!(counts.get("taplo"), Some(&1));
    }
}
