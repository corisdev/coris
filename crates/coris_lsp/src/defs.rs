//! Which language servers exist and which files they serve (research R5,
//! data-model.md `ServerDef`).

use std::collections::BTreeMap;
use std::path::Path;

use coris_settings::LspSettings;

/// A server Coris knows how to install (`053` US3, data-model.md
/// `BuiltIn`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BuiltIn {
    RustAnalyzer,
    Taplo,
    TypeScript,
    Gopls,
    Pyright,
    Json,
    Yaml,
    Html,
    Css,
}

/// What one install puts on the machine; some packages give several
/// servers (data-model.md `Package`, research R1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Package {
    RustAnalyzer,
    Taplo,
    TypeScript,
    Pyright,
    VscodeLangservers,
    Yaml,
    Gopls,
}

/// Where a package comes from (research R2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A `.gz` release asset on GitHub.
    GitHub,
    /// npm packages, installed together; the first is the main one.
    Npm(&'static [&'static str]),
    /// A Go module built with `go install`.
    Go(&'static str),
}

/// One row of the catalogue.
struct Entry {
    kind: BuiltIn,
    name: &'static str,
    language: &'static str,
    language_id: &'static str,
    extensions: &'static [&'static str],
    file_names: &'static [&'static str],
    args: &'static [&'static str],
    package: Package,
    /// The npm package and its `bin` entry that starts the server.
    npm_bin: Option<(&'static str, &'static str)>,
}

const CATALOGUE: [Entry; 9] = [
    Entry {
        kind: BuiltIn::RustAnalyzer,
        name: "rust-analyzer",
        language: "Rust",
        language_id: "rust",
        extensions: &["rs"],
        file_names: &[],
        args: &[],
        package: Package::RustAnalyzer,
        npm_bin: None,
    },
    Entry {
        kind: BuiltIn::Taplo,
        name: "taplo",
        language: "TOML",
        language_id: "toml",
        extensions: &["toml"],
        file_names: &[],
        args: &["lsp", "stdio"],
        package: Package::Taplo,
        npm_bin: None,
    },
    Entry {
        kind: BuiltIn::TypeScript,
        name: "typescript-language-server",
        language: "TypeScript",
        language_id: "typescript",
        extensions: &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::TypeScript,
        npm_bin: Some(("typescript-language-server", "typescript-language-server")),
    },
    Entry {
        kind: BuiltIn::Gopls,
        name: "gopls",
        language: "Go",
        language_id: "go",
        extensions: &["go"],
        file_names: &["go.mod", "go.work"],
        args: &[],
        package: Package::Gopls,
        npm_bin: None,
    },
    Entry {
        kind: BuiltIn::Pyright,
        name: "pyright",
        language: "Python",
        language_id: "python",
        extensions: &["py", "pyi"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::Pyright,
        npm_bin: Some(("pyright", "pyright-langserver")),
    },
    Entry {
        kind: BuiltIn::Json,
        name: "vscode-json-language-server",
        language: "JSON",
        language_id: "json",
        extensions: &["json", "jsonc"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::VscodeLangservers,
        npm_bin: Some((
            "vscode-langservers-extracted",
            "vscode-json-language-server",
        )),
    },
    Entry {
        kind: BuiltIn::Yaml,
        name: "yaml-language-server",
        language: "YAML",
        language_id: "yaml",
        extensions: &["yaml", "yml"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::Yaml,
        npm_bin: Some(("yaml-language-server", "yaml-language-server")),
    },
    Entry {
        kind: BuiltIn::Html,
        name: "vscode-html-language-server",
        language: "HTML",
        language_id: "html",
        extensions: &["html", "htm"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::VscodeLangservers,
        npm_bin: Some((
            "vscode-langservers-extracted",
            "vscode-html-language-server",
        )),
    },
    Entry {
        kind: BuiltIn::Css,
        name: "vscode-css-language-server",
        language: "CSS",
        language_id: "css",
        extensions: &["css", "scss", "less"],
        file_names: &[],
        args: &["--stdio"],
        package: Package::VscodeLangservers,
        npm_bin: Some(("vscode-langservers-extracted", "vscode-css-language-server")),
    },
];

/// `languageId`s that differ from the server's own, by extension or file
/// name.
const LANGUAGE_IDS: [(&str, &str); 10] = [
    ("tsx", "typescriptreact"),
    ("js", "javascript"),
    ("mjs", "javascript"),
    ("cjs", "javascript"),
    ("jsx", "javascriptreact"),
    ("scss", "scss"),
    ("less", "less"),
    ("jsonc", "jsonc"),
    ("go.mod", "go.mod"),
    ("go.work", "go.work"),
];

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

    /// The package that provides it; declared servers have none.
    pub fn package(&self) -> Option<Package> {
        match self.program {
            Program::BuiltIn { kind, .. } => Some(kind.package()),
            Program::Declared { .. } => None,
        }
    }

    /// `languageId` in `didOpen` for `path`: `typescriptreact` for a
    /// `.tsx` file, the server's own otherwise.
    pub fn language_id_for(&self, path: &Path) -> String {
        if self.is_declared() {
            return self.language_id.clone();
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        LANGUAGE_IDS
            .iter()
            .find(|(key, _)| *key == name || *key == ext)
            .map_or_else(|| self.language_id.clone(), |(_, id)| (*id).to_owned())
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
    pub const ALL: [BuiltIn; 9] = [
        BuiltIn::RustAnalyzer,
        BuiltIn::Taplo,
        BuiltIn::TypeScript,
        BuiltIn::Gopls,
        BuiltIn::Pyright,
        BuiltIn::Json,
        BuiltIn::Yaml,
        BuiltIn::Html,
        BuiltIn::Css,
    ];

    fn entry(self) -> &'static Entry {
        CATALOGUE
            .iter()
            .find(|e| e.kind == self)
            .expect("every server is in the catalogue")
    }

    /// The settings name, also the program looked for on `PATH`.
    pub fn name(self) -> &'static str {
        self.entry().name
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }

    /// Arguments that start the server on stdio.
    pub fn default_args(self) -> Vec<String> {
        self.entry().args.iter().map(|a| a.to_string()).collect()
    }

    pub fn language(self) -> &'static str {
        self.entry().language
    }

    pub fn package(self) -> Package {
        self.entry().package
    }

    /// The npm package and `bin` entry that start it, for npm servers.
    pub fn npm_bin(self) -> Option<(&'static str, &'static str)> {
        self.entry().npm_bin
    }

    fn def(self, path: Option<String>, args: Option<Vec<String>>) -> ServerDef {
        let entry = self.entry();
        ServerDef {
            name: entry.name.into(),
            extensions: entry.extensions.iter().map(|e| e.to_string()).collect(),
            file_names: entry.file_names.iter().map(|f| f.to_string()).collect(),
            program: Program::BuiltIn {
                kind: self,
                path,
                args: args.unwrap_or_else(|| self.default_args()),
            },
            language: entry.language.into(),
            language_id: entry.language_id.into(),
        }
    }
}

impl Package {
    pub const ALL: [Package; 7] = [
        Package::RustAnalyzer,
        Package::Taplo,
        Package::TypeScript,
        Package::Pyright,
        Package::VscodeLangservers,
        Package::Yaml,
        Package::Gopls,
    ];

    /// Its folder under `<data>/lsp/`.
    pub fn name(self) -> &'static str {
        match self {
            Self::RustAnalyzer => "rust-analyzer",
            Self::Taplo => "taplo",
            Self::TypeScript => "typescript",
            Self::Pyright => "pyright",
            Self::VscodeLangservers => "vscode-langservers",
            Self::Yaml => "yaml",
            Self::Gopls => "gopls",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    /// The language the offer names when no file says which.
    pub fn label(self) -> &'static str {
        match self {
            Self::VscodeLangservers => "JSON, HTML and CSS",
            _ => self.servers()[0].language(),
        }
    }

    pub fn source(self) -> Source {
        match self {
            Self::RustAnalyzer | Self::Taplo => Source::GitHub,
            Self::TypeScript => Source::Npm(&["typescript-language-server", "typescript"]),
            Self::Pyright => Source::Npm(&["pyright"]),
            Self::VscodeLangservers => Source::Npm(&["vscode-langservers-extracted"]),
            Self::Yaml => Source::Npm(&["yaml-language-server"]),
            Self::Gopls => Source::Go("golang.org/x/tools/gopls"),
        }
    }

    /// Runs on Node.js (research R3).
    pub fn needs_node(self) -> bool {
        matches!(self.source(), Source::Npm(_))
    }

    /// The servers it provides.
    pub fn servers(self) -> Vec<BuiltIn> {
        BuiltIn::ALL
            .into_iter()
            .filter(|b| b.package() == self)
            .collect()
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

    fn served_by(defs: &[ServerDef], path: &str) -> Vec<String> {
        servers_for(defs, Path::new(path))
            .iter()
            .map(|d| d.name.clone())
            .collect()
    }

    #[test]
    fn no_two_catalogue_servers_share_a_file() {
        let (defs, _) = definitions(&LspSettings::default());
        let mut seen = std::collections::BTreeSet::new();
        for def in &defs {
            for key in def.extensions.iter().chain(&def.file_names) {
                assert!(seen.insert(key.clone()), "{key} served twice");
            }
        }
    }

    #[test]
    fn the_catalogue_finds_the_server_and_its_package() {
        let (defs, _) = definitions(&LspSettings::default());
        for (file, server, package) in [
            (
                "/w/src/App.tsx",
                "typescript-language-server",
                Package::TypeScript,
            ),
            ("/w/go.mod", "gopls", Package::Gopls),
            ("/w/x.pyi", "pyright", Package::Pyright),
            (
                "/w/a.jsonc",
                "vscode-json-language-server",
                Package::VscodeLangservers,
            ),
            ("/w/b.yml", "yaml-language-server", Package::Yaml),
            (
                "/w/c.htm",
                "vscode-html-language-server",
                Package::VscodeLangservers,
            ),
            (
                "/w/d.less",
                "vscode-css-language-server",
                Package::VscodeLangservers,
            ),
        ] {
            assert_eq!(served_by(&defs, file), [server], "{file}");
            let def = servers_for(&defs, Path::new(file))[0];
            assert_eq!(def.package(), Some(package), "{file}");
        }
        assert_eq!(Package::VscodeLangservers.servers().len(), 3);
        for package in Package::ALL {
            assert_eq!(Package::from_name(package.name()), Some(package));
            assert!(!package.servers().is_empty());
        }
        assert!(Package::TypeScript.needs_node());
        assert!(!Package::Gopls.needs_node());
        assert_eq!(Package::TypeScript.label(), "TypeScript");
    }

    #[test]
    fn language_ids_follow_the_file() {
        let (defs, _) = definitions(&LspSettings::default());
        let id =
            |file: &str| servers_for(&defs, Path::new(file))[0].language_id_for(Path::new(file));
        assert_eq!(id("a.tsx"), "typescriptreact");
        assert_eq!(id("a.ts"), "typescript");
        assert_eq!(id("a.mjs"), "javascript");
        assert_eq!(id("a.jsx"), "javascriptreact");
        assert_eq!(id("go.mod"), "go.mod");
        assert_eq!(id("main.go"), "go");
        assert_eq!(id("a.rs"), "rust");
    }

    #[test]
    fn a_declared_server_still_answers_first() {
        let mut settings = LspSettings::default();
        settings
            .servers
            .insert("deno".into(), declared("deno", &["ts"]));
        let (defs, _) = definitions(&settings);
        assert_eq!(
            served_by(&defs, "/w/a.ts"),
            ["deno", "typescript-language-server"]
        );
        assert_eq!(servers_for(&defs, Path::new("/w/a.ts"))[0].package(), None);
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
