//! Which agents exist and where their adapters are (research R12).
//!
//! Detection runs nothing: it only checks files, in the order Coris's own
//! install, the login `PATH`, then the pinned `npx` package (FR-002).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::adapters::{self, InstalledAdapter, Version};
use crate::{AgentDefinition, InstallRecipe};

/// How a command was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// Installed by Coris under `<data>/agents/<id>`.
    Managed,
    /// On the login `PATH`.
    Path,
    /// Fetched by `npx` on first start.
    Npx,
}

/// The adapter command to spawn: the first hit of R12's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub via: Via,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    Found {
        acp: Option<ResolvedCommand>,
        cli: Option<PathBuf>,
    },
    Missing {
        program: String,
        /// A built-in Coris can install with `npm`.
        installable: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSource {
    Builtin,
    User,
}

/// What the New session dialog lists (US1.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEntry {
    pub definition: AgentDefinition,
    pub installed: Installed,
    pub source: AgentSource,
}

impl AgentEntry {
    pub fn acp(&self) -> Option<&ResolvedCommand> {
        match &self.installed {
            Installed::Found { acp, .. } => acp.as_ref(),
            Installed::Missing { .. } => None,
        }
    }

    pub fn cli(&self) -> Option<&Path> {
        match &self.installed {
            Installed::Found { cli, .. } => cli.as_deref(),
            Installed::Missing { .. } => None,
        }
    }

    pub fn is_found(&self) -> bool {
        matches!(self.installed, Installed::Found { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("agent `{id}`: {reason}")]
    InvalidEntry { id: String, reason: String },
}

/// Finds programs by file checks only: the login `PATH` and Coris's agents
/// folder.
#[derive(Debug, Clone)]
pub struct CommandLookup {
    path: Vec<PathBuf>,
    agents_dir: PathBuf,
    /// By agent id, the version the user went back from (`061`).
    declined: BTreeMap<String, Version>,
}

impl CommandLookup {
    pub fn new(env: &[(OsString, OsString)], agents_dir: PathBuf) -> Self {
        let path = env
            .iter()
            .find(|(k, _)| k == "PATH")
            .map(|(_, v)| std::env::split_paths(v).collect())
            .unwrap_or_default();
        CommandLookup {
            path,
            agents_dir,
            declined: BTreeMap::new(),
        }
    }

    pub fn with_declined(mut self, declined: BTreeMap<String, Version>) -> Self {
        self.declined = declined;
        self
    }

    pub fn agents_dir(&self) -> &Path {
        &self.agents_dir
    }

    /// The executable `program` names: a path as given, or the first match
    /// on `PATH`. Nothing is run.
    pub fn find(&self, program: &str) -> Option<PathBuf> {
        let given = Path::new(program);
        if given.components().count() > 1 {
            return is_executable(given).then(|| given.to_path_buf());
        }
        self.path.iter().find_map(|dir| {
            candidates(program)
                .into_iter()
                .map(|name| dir.join(name))
                .find(|p| is_executable(p))
        })
    }

    /// Coris's own install of a built-in's adapter.
    pub fn managed(&self, id: &str, recipe: &InstallRecipe) -> Option<InstalledAdapter> {
        let installed = adapters::installed(&self.agents_dir, id, recipe);
        adapters::active(&installed, &recipe.pin(), self.declined.get(id)).cloned()
    }

    /// The adapter command, in the order managed → `PATH` → pinned `npx`.
    pub fn resolve_acp(&self, def: &AgentDefinition) -> Option<ResolvedCommand> {
        let acp = def.acp.as_ref()?;
        if let Some(recipe) = &def.install
            && let Some(adapter) = self.managed(&def.id, recipe)
        {
            return Some(ResolvedCommand {
                program: adapter.program,
                args: acp.args.clone(),
                via: Via::Managed,
            });
        }
        if let Some(program) = self.find(&acp.program) {
            return Some(ResolvedCommand {
                program,
                args: acp.args.clone(),
                via: Via::Path,
            });
        }
        let recipe = def.install.as_ref()?;
        let npx = self.find("npx")?;
        let mut args = vec![
            "-y".to_owned(),
            format!("{}@{}", recipe.npm_package, recipe.version),
        ];
        args.extend(acp.args.iter().cloned());
        Some(ResolvedCommand {
            program: npx,
            args,
            via: Via::Npx,
        })
    }

    fn installed(&self, def: &AgentDefinition) -> Installed {
        let acp = self.resolve_acp(def);
        let cli = def.cli.as_ref().and_then(|c| self.find(&c.program));
        if acp.is_some() || cli.is_some() {
            return Installed::Found { acp, cli };
        }
        let program = def
            .acp
            .as_ref()
            .or(def.cli.as_ref())
            .map(|c| c.program.clone())
            .unwrap_or_default();
        Installed::Missing {
            program,
            installable: def.install.is_some() && self.find("npm").is_some(),
        }
    }
}

/// Names the Claude Code the adapter runs, in place of the one it brings.
pub const CLAUDE_EXECUTABLE: &str = "CLAUDE_CODE_EXECUTABLE";

/// Makes the built-in Claude Code chat with the `claude` on `PATH` (`062`).
/// The path is the one found, not what it links to, so an update in place
/// is followed. Without one the adapter's own stays. Nothing is run.
pub fn use_installed_claude(builtin: &mut [AgentDefinition], lookup: &CommandLookup) {
    if let Some(claude) = builtin.iter_mut().find(|a| a.id == "claude-code")
        && let Some(program) = claude.cli.as_ref().and_then(|c| lookup.find(&c.program))
    {
        claude
            .env
            .insert(CLAUDE_EXECUTABLE.into(), program.display().to_string());
    }
}

/// The names to look for: on Windows, with the usual extensions.
pub(crate) fn candidates(program: &str) -> Vec<String> {
    if cfg!(windows) {
        ["", ".exe", ".cmd", ".bat"]
            .iter()
            .map(|ext| format!("{program}{ext}"))
            .collect()
    } else {
        vec![program.to_owned()]
    }
}

pub(crate) fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The agents Coris knows: built-ins first, then the user's, a user entry
/// replacing a built-in with the same id (FR-001).
#[derive(Debug, Clone, Default)]
pub struct Registry {
    entries: Vec<AgentEntry>,
}

impl Registry {
    pub fn new(
        builtin: Vec<AgentDefinition>,
        user: Vec<AgentDefinition>,
        lookup: &CommandLookup,
    ) -> (Registry, Vec<RegistryError>) {
        let mut entries: Vec<AgentEntry> = builtin
            .into_iter()
            .map(|definition| AgentEntry {
                installed: lookup.installed(&definition),
                definition,
                source: AgentSource::Builtin,
            })
            .collect();
        let mut errors = Vec::new();
        for definition in user {
            let reason = if definition.name.trim().is_empty() {
                Some("a name is required")
            } else if definition.acp.is_none() && definition.cli.is_none() {
                Some("`acp` or `cli` is required")
            } else if [&definition.acp, &definition.cli]
                .into_iter()
                .flatten()
                .any(|c| c.program.trim().is_empty())
            {
                Some("a command needs a program")
            } else {
                None
            };
            if let Some(reason) = reason {
                errors.push(RegistryError::InvalidEntry {
                    id: definition.id.clone(),
                    reason: reason.into(),
                });
                continue;
            }
            let entry = AgentEntry {
                installed: lookup.installed(&definition),
                definition,
                source: AgentSource::User,
            };
            match entries
                .iter_mut()
                .find(|e| e.definition.id == entry.definition.id)
            {
                Some(slot) => *slot = entry,
                None => entries.push(entry),
            }
        }
        (Registry { entries }, errors)
    }

    pub fn entries(&self) -> &[AgentEntry] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&AgentEntry> {
        self.entries.iter().find(|e| e.definition.id == id)
    }

    /// The agent to preselect: `id` when it is found, else the first found.
    pub fn default(&self, id: &str) -> Option<&AgentEntry> {
        self.get(id)
            .filter(|e| e.is_found())
            .or_else(|| self.entries.iter().find(|e| e.is_found()))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{Command, builtin_agents};
    use std::os::unix::fs::PermissionsExt as _;

    /// An executable that would fail the test if anything ran it.
    fn fake_exe(dir: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        let marker = dir.join(format!("{name}.ran"));
        std::fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn env(path: &Path) -> Vec<(OsString, OsString)> {
        vec![("PATH".into(), path.as_os_str().to_owned())]
    }

    fn claude() -> AgentDefinition {
        builtin_agents().remove(0)
    }

    #[test]
    fn resolution_order_is_managed_then_path_then_npx() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        let agents = tmp.path().join("agents");
        fake_exe(&bin, "npx");
        let lookup = CommandLookup::new(&env(&bin), agents.clone());
        let npx = lookup.resolve_acp(&claude()).unwrap();
        assert_eq!(npx.via, Via::Npx);
        assert_eq!(
            npx.args,
            [
                "-y".to_owned(),
                format!(
                    "@agentclientprotocol/claude-agent-acp@{}",
                    crate::CLAUDE_AGENT_ACP_VERSION
                )
            ]
        );

        fake_exe(&bin, "claude-agent-acp");
        assert_eq!(lookup.resolve_acp(&claude()).unwrap().via, Via::Path);

        let recipe = claude().install.unwrap();
        crate::testing::fake_adapter(&agents.join("claude-code"), &recipe, &recipe.version);
        let managed = lookup.resolve_acp(&claude()).unwrap();
        assert_eq!(managed.via, Via::Managed);
        assert!(managed.program.starts_with(&agents));

        // Detection ran nothing.
        let ran = std::fs::read_dir(&bin)
            .unwrap()
            .any(|e| e.unwrap().path().extension().is_some_and(|x| x == "ran"));
        assert!(!ran);
    }

    #[test]
    fn the_installed_claude_is_named_by_its_path_on_path() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        let lookup = CommandLookup::new(&env(&bin), tmp.path().join("agents"));
        let mut agents = builtin_agents();
        use_installed_claude(&mut agents, &lookup);
        assert_eq!(agents, builtin_agents(), "no claude: the adapter's own");

        let version = fake_exe(&tmp.path().join("versions"), "2.1.353");
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(&version, bin.join("claude")).unwrap();
        fake_exe(&bin, "codex");
        use_installed_claude(&mut agents, &lookup);
        let link = bin.join("claude").display().to_string();
        assert_eq!(agents[0].env[CLAUDE_EXECUTABLE], link);
        assert_eq!(agents[1..], builtin_agents()[1..], "Claude Code only");
        assert!(!version.with_file_name("2.1.353.ran").exists());
    }

    #[test]
    fn a_missing_program_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let lookup = CommandLookup::new(&env(tmp.path()), tmp.path().join("agents"));
        let (registry, errors) = Registry::new(builtin_agents(), vec![], &lookup);
        assert!(errors.is_empty());
        assert_eq!(
            registry.get("codex").unwrap().installed,
            Installed::Missing {
                program: "codex-acp".into(),
                installable: false
            }
        );
        assert!(registry.default("claude-code").is_none());

        fake_exe(tmp.path(), "npm");
        let (registry, _) = Registry::new(builtin_agents(), vec![], &lookup);
        assert!(matches!(
            registry.get("codex").unwrap().installed,
            Installed::Missing {
                installable: true,
                ..
            }
        ));
    }

    #[test]
    fn user_entries_override_by_id_and_come_after_builtins() {
        let tmp = tempfile::tempdir().unwrap();
        fake_exe(tmp.path(), "my-claude");
        fake_exe(tmp.path(), "gemini");
        let lookup = CommandLookup::new(&env(tmp.path()), tmp.path().join("agents"));
        let user = vec![
            AgentDefinition {
                id: "gemini".into(),
                name: "Gemini CLI".into(),
                acp: Some(Command::new("gemini", &["--experimental-acp"])),
                cli: Some(Command::new("gemini", &[])),
                env: Default::default(),
                install: None,
            },
            AgentDefinition {
                id: "claude-code".into(),
                name: "My Claude".into(),
                acp: Some(Command::new("my-claude", &[])),
                cli: None,
                env: Default::default(),
                install: None,
            },
        ];
        let (registry, errors) = Registry::new(builtin_agents(), user, &lookup);
        assert!(errors.is_empty());
        let ids: Vec<_> = registry
            .entries()
            .iter()
            .map(|e| e.definition.id.as_str())
            .collect();
        assert_eq!(ids, ["claude-code", "codex", "gemini"]);
        let claude = registry.get("claude-code").unwrap();
        assert_eq!(claude.definition.name, "My Claude");
        assert_eq!(claude.source, AgentSource::User);
        assert_eq!(claude.acp().unwrap().via, Via::Path);
        assert_eq!(
            registry.get("gemini").unwrap().acp().unwrap().args,
            ["--experimental-acp"]
        );
        assert_eq!(
            registry.default("codex").unwrap().definition.id,
            "claude-code"
        );
    }

    #[test]
    fn an_invalid_entry_is_skipped_and_the_rest_load() {
        let tmp = tempfile::tempdir().unwrap();
        let lookup = CommandLookup::new(&env(tmp.path()), tmp.path().join("agents"));
        let bad = AgentDefinition {
            id: "bad".into(),
            name: "Bad".into(),
            acp: None,
            cli: None,
            env: Default::default(),
            install: None,
        };
        let (registry, errors) = Registry::new(builtin_agents(), vec![bad], &lookup);
        assert_eq!(registry.entries().len(), 2);
        assert!(matches!(&errors[..], [RegistryError::InvalidEntry { id, .. }] if id == "bad"));
    }

    #[test]
    fn a_managed_version_is_chosen_by_pin_and_choice() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        let agents = tmp.path().join("agents");
        fake_exe(&bin, "npx");
        let recipe = claude().install.unwrap();
        let put = |version: &str| {
            crate::testing::fake_adapter(
                &agents.join("claude-code").join(version),
                &recipe,
                version,
            )
        };
        let lookup = CommandLookup::new(&env(&bin), agents.clone());
        // Below the pin: not used.
        put("0.0.1");
        assert_eq!(lookup.resolve_acp(&claude()).unwrap().via, Via::Npx);
        put(&recipe.version);
        put("99.0.0");
        let used = |lookup: &CommandLookup| lookup.resolve_acp(&claude()).unwrap().program;
        assert!(used(&lookup).starts_with(agents.join("claude-code/99.0.0")));
        let declined = BTreeMap::from([("claude-code".to_owned(), Version::new(99, 0, 0))]);
        let lookup = lookup.with_declined(declined);
        assert!(used(&lookup).starts_with(agents.join("claude-code").join(&recipe.version)));
    }
}
