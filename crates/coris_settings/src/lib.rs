//! Layered settings.
//!
//! Settings are resolved from three layers, later layers overriding earlier
//! ones: user (`~/.config/coris/settings.json`), workspace (the `settings` key
//! of the `.coris-workspace` file) and project (`<project>/.coris/settings.json`).
//! User and project files are JSON with comments and trailing commas.
//!
//! This crate owns the settings schema and the layers: [`SettingsStore`] reads
//! the three files, merges them per key (the most specific layer wins),
//! reloads a layer when its file changes, and writes one key to one layer
//! without touching the rest of the file.

mod appearance;
pub mod keymap;
mod layers;
mod write;

use std::collections::BTreeMap;
use std::path::Path;

pub use appearance::{
    AppearanceSettings, ChatWidth, ColorTheme, Density, FontInUse, FontNote, FontRow, FontUse,
    ReduceMotion,
};
pub use layers::{Layer, LayerError, SettingsStore};

/// The content of one layer: a JSON object.
pub type Table = serde_json::Map<String, serde_json::Value>;

pub use write::{Scope, SettingsError};

/// Dotted keys (and whole sections) that only the user layer may set. A
/// workspace or project layer that sets one is ignored.
pub const USER_ONLY: &[&str] = &[
    "appearance",
    "startup",
    "terminal",
    "agents",
    "notifications",
    "updates",
    "chat.installed_claude_code",
    "chat.suggest_next",
    "chat.draft_agent",
    "lsp.auto_download",
    "lsp.folders",
    "git.pull_request.status",
];

use serde::{Deserialize, Serialize};

/// Where a settings layer was read from, in increasing order of precedence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingsScope {
    User,
    Workspace,
    Project,
}

/// Fully resolved settings for one project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub lsp: LspSettings,
    pub files: FilesSettings,
    pub search: SearchSettings,
    pub editor: EditorSettings,
    pub startup: StartupSettings,
    pub terminal: TerminalSettings,
    pub sessions: SessionSettings,
    pub notifications: NotificationSettings,
    pub updates: UpdateSettings,
    pub git: GitSettings,
    pub chat: ChatSettings,
}

/// A text size in pixels between `MIN` and `MAX`. A number out of range is
/// clamped to it and a fraction rounded, so a size typed by hand still
/// applies; anything else is a wrongly typed value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "f64")]
pub struct PixelSize<const MIN: u16, const MAX: u16>(u16);

/// `editor.font_size`, `terminal.font_size` and `chat.font_size`.
pub type FontSize = PixelSize<8, 32>;

/// `appearance.interface_font_size` and `appearance.code_font_size`.
pub type AppearanceSize = PixelSize<11, 18>;

impl<const MIN: u16, const MAX: u16> PixelSize<MIN, MAX> {
    pub const MIN: u16 = MIN;
    pub const MAX: u16 = MAX;

    /// `px` clamped to [`MIN`](Self::MIN)..=[`MAX`](Self::MAX).
    pub const fn new(px: u16) -> Self {
        Self(if px < MIN {
            MIN
        } else if px > MAX {
            MAX
        } else {
            px
        })
    }

    pub const fn px(self) -> u16 {
        self.0
    }
}

impl<const MIN: u16, const MAX: u16> From<f64> for PixelSize<MIN, MAX> {
    fn from(px: f64) -> Self {
        Self::new(px.round().clamp(0., f64::from(u16::MAX)) as u16)
    }
}

/// The chat transcript, from every layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    /// Messages; the composer's text is one pixel larger.
    pub font_size: FontSize,
    /// The built-in Claude Code chats with the `claude` on the login `PATH`
    /// instead of the one its adapter brings (`062`). User only.
    pub installed_claude_code: bool,
    /// The agent suggests the next message after a turn (`059`). User only.
    pub suggest_next: bool,
    /// The agent that drafts commit messages and pull requests (`031`);
    /// `None` is the first installed chat agent. User only.
    pub draft_agent: Option<String>,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            font_size: FontSize::new(14),
            installed_claude_code: false,
            suggest_next: true,
            draft_agent: None,
        }
    }
}

/// Which branches the Git Graph draws when it opens a repository (`026`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphBranches {
    /// Every branch.
    #[default]
    All,
    /// The current branch and the default branch.
    CurrentAndMain,
    /// The current branch, or HEAD when detached.
    Current,
}

/// What the Git Graph shows (`026`), from every layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphSettings {
    pub branches: GraphBranches,
    pub show_stashes: bool,
    pub show_tags: bool,
    /// Commits only HEAD's reflog reaches.
    pub include_reflog_commits: bool,
    pub first_parent_only: bool,
}

impl Default for GraphSettings {
    fn default() -> Self {
        Self {
            branches: GraphBranches::All,
            show_stashes: true,
            show_tags: true,
            include_reflog_commits: false,
            first_parent_only: false,
        }
    }
}

/// The Git page of Settings (`026`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GitSettings {
    pub graph: GraphSettings,
    /// Pull request creation (`031`), written at a repository's scope.
    pub pull_request: PullRequestSettings,
}

/// Where Create Pull Request pushes and which page it opens (`031`). `None`
/// fields are worked out from the repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PullRequestSettings {
    /// Guessed from the destination remote's host when `None`.
    pub provider: Option<PullRequestProvider>,
    /// The remote the branch is pushed to; the default remote when `None`.
    pub source: Option<String>,
    /// The remote the pull request targets; the source when `None`.
    pub destination: Option<String>,
    /// The base branch; `031` US2.3's order when `None`.
    pub destination_branch: Option<String>,
    /// Show how the pull request stands, read with `gh` (`074`). User only.
    pub status: bool,
}

impl Default for PullRequestSettings {
    fn default() -> Self {
        Self {
            provider: None,
            source: None,
            destination: None,
            destination_branch: None,
            status: true,
        }
    }
}

/// The hosting service of a pull request (`031`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PullRequestProvider {
    #[serde(rename = "github")]
    GitHub,
    #[serde(rename = "gitlab")]
    GitLab,
}

/// System notifications (`014`). User only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    /// A session asks for permission (`014` US5).
    pub needs_you: NotifyWhen,
    /// A session finishes a turn.
    pub finished: NotifyWhen,
    /// A session fails.
    pub failed: NotifyWhen,
    /// A session's pull request changes in a way worth a look (`074` US4).
    pub pull_request: NotifyWhen,
    /// Play the system's default sound with a notification.
    pub sound: bool,
}

/// When one kind of event shows a system notification (`014` FR-012).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyWhen {
    /// Even while Coris is in front.
    Always,
    /// Only while another app is in front.
    #[default]
    Background,
    Never,
}

impl NotifyWhen {
    /// Whether an event is shown, given whether Coris is in front.
    pub fn allows(self, in_front: bool) -> bool {
        match self {
            NotifyWhen::Always => true,
            NotifyWhen::Background => !in_front,
            NotifyWhen::Never => false,
        }
    }
}

/// Which releases "Check now" counts (`014`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    /// Releases only.
    #[default]
    Stable,
    /// Pre-releases too.
    Preview,
}

/// The update check (`014`) and automatic updates (`045`). User only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub channel: UpdateChannel,
    /// "Check for updates automatically": check on its own, 10 s after
    /// start and every 6 hours; Off, Coris never checks on its own (`047`).
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            channel: UpdateChannel::Stable,
            auto_check: true,
        }
    }
}

/// Where a new session works by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunIn {
    /// A new git worktree on its own branch.
    #[default]
    Worktree,
    /// The folder itself.
    Folder,
}

/// Defaults of the New session dialog (`014`), from every layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSettings {
    pub default_agent: String,
    pub run_in: RunIn,
    /// `~` is the home directory.
    pub worktree_location: String,
    pub branch_prefix: String,
    /// Remove a session's worktree once its branch is merged (`014` US4.8).
    pub remove_after_merge: bool,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            default_agent: "claude-code".into(),
            run_in: RunIn::Worktree,
            worktree_location: "~/.coris/worktrees".into(),
            branch_prefix: "agent/".into(),
            remove_after_merge: true,
        }
    }
}

/// A command line in an agent entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandSettings {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// CLI only: the arguments that open one of the agent's own sessions,
    /// `{session}` standing for its id (`012` R1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<Vec<String>>,
}

/// One `agents.<id>` entry. User only: an agent entry is a command Coris
/// runs (research R12).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    pub name: String,
    pub acp: Option<CommandSettings>,
    pub cli: Option<CommandSettings>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesSettings {
    /// Leave ignored entries out of Files instead of dimming them.
    pub hide_ignored: bool,
}

/// Search and the command palette's files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// Skip what ignore rules match.
    pub use_ignore_files: bool,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            use_ignore_files: true,
        }
    }
}

/// When the editor writes a changed file by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSave {
    #[default]
    Off,
    /// One second after the last edit.
    AfterDelay,
    /// When the buffer or the window loses focus.
    OnFocusChange,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    pub auto_save: AutoSave,
    /// The language server formats a file the user saves; not one auto save
    /// writes (`075` FR-011).
    pub format_on_save: bool,
    /// Ask before closing a tab with unsaved changes.
    pub confirm_close_unsaved: bool,
    /// Wrap long lines at the edge of the editor (View › Word Wrap, Alt Z).
    pub word_wrap: bool,
    /// Mark spaces and tabs (View › Render Whitespace).
    pub render_whitespace: bool,
    /// Markdown files opened from the Explorer or Changes, and restored
    /// with the workspace, show rendered.
    pub markdown_preview: bool,
    pub font_size: FontSize,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            auto_save: AutoSave::Off,
            format_on_save: false,
            confirm_close_unsaved: true,
            word_wrap: false,
            render_whitespace: false,
            markdown_preview: true,
            font_size: FontSize::new(13),
        }
    }
}

/// What Coris opens when it starts without a path. User only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupOpen {
    /// The workspace that was open last.
    Last,
    /// The Welcome screen (the default, `009`).
    #[default]
    Welcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupSettings {
    pub open: StartupOpen,
    /// List the saved sessions when a workspace opens (`014`).
    pub restore_sessions: bool,
    /// Ask before quitting (⌘Q); the dialog's "Don't ask again" turns it off.
    pub confirm_quit: bool,
}

impl Default for StartupSettings {
    fn default() -> Self {
        Self {
            open: StartupOpen::Welcome,
            restore_sessions: true,
            confirm_quit: true,
        }
    }
}

/// The side of the terminal its tabs are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabsLocation {
    Left,
    Right,
    #[default]
    Top,
    Bottom,
}

/// Which program a new terminal runs, and how terminals look. User only: a
/// repository must not choose a program Coris starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    /// `None` runs the user's own shell.
    pub shell: Option<String>,
    /// Arguments for `shell`.
    pub args: Vec<String>,
    pub font_size: FontSize,
    pub tabs_location: TabsLocation,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            shell: None,
            args: Vec::new(),
            font_size: FontSize::new(13),
            tabs_location: TabsLocation::default(),
        }
    }
}

/// Language server settings (`019`, `contracts/settings.md`).
///
/// No setting turns a folder's servers on: a language server runs code
/// chosen by the repository, so the user turns them on each time the folder
/// is opened (`coris_lsp::plan`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspSettings {
    /// Each folder's own server switches, keyed by [`folder_key`]. User
    /// layer only ([`USER_ONLY`]), so a repository cannot change them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, LspFolderSettings>,
    /// Whether Coris may download a built-in server it cannot find. User
    /// layer only ([`USER_ONLY`]).
    pub auto_download: bool,
    /// Per-server overrides and declared servers, keyed by server name (for
    /// example `rust-analyzer`).
    pub servers: BTreeMap<String, LspServerSettings>,
}

impl Default for LspSettings {
    fn default() -> Self {
        Self {
            folders: BTreeMap::new(),
            auto_download: true,
            servers: BTreeMap::new(),
        }
    }
}

/// One `lsp.servers.<name>` entry. An entry with `command` declares a
/// server; one without overrides a built-in server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspServerSettings {
    pub enabled: bool,
    /// A built-in server's program, used instead of looking for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Arguments for the program (built-in or declared).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// A declared server's program.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// File extensions a declared server serves, without the dot.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// File names a declared server serves (`go.mod`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_names: Vec<String>,
}

impl Default for LspServerSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            path: None,
            args: None,
            command: None,
            extensions: Vec::new(),
            file_names: Vec::new(),
        }
    }
}

/// One `lsp.folders.<path>` entry: a folder's lasting per-server switches.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspFolderSettings {
    /// Servers turned off or on for this folder only.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub servers: BTreeMap<String, LspFolderServer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LspFolderServer {
    pub enabled: bool,
}

impl Default for LspFolderServer {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// The key of a folder in [`LspSettings::folders`]: its full path.
pub fn folder_key(root: &Path) -> String {
    root.to_string_lossy().into_owned()
}

impl LspSettings {
    /// Whether `server` is on for `root`: the folder's own switch for it
    /// when there is one (Settings › Language servers), else
    /// `lsp.servers.<name>.enabled`, which applies to every folder.
    pub fn server_allowed(&self, root: &Path, server: &str) -> bool {
        match self
            .folders
            .get(&folder_key(root))
            .and_then(|f| f.servers.get(server))
        {
            Some(own) => own.enabled,
            None => self.servers.get(server).is_none_or(|s| s.enabled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_and_startup_have_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.files.hide_ignored);
        assert!(settings.search.use_ignore_files);
        assert_eq!(settings.startup.open, StartupOpen::Welcome);
    }

    #[test]
    fn startup_open_parses_and_rejects_unknown_values() {
        let settings: Settings =
            serde_json::from_str(r#"{"startup": {"open": "welcome"}}"#).unwrap();
        assert_eq!(settings.startup.open, StartupOpen::Welcome);
        assert!(serde_json::from_str::<Settings>(r#"{"startup": {"open": "nowhere"}}"#).is_err());
    }

    #[test]
    fn sessions_have_the_014_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.sessions.default_agent, "claude-code");
        assert_eq!(settings.sessions.run_in, RunIn::Worktree);
        assert_eq!(settings.sessions.worktree_location, "~/.coris/worktrees");
        assert_eq!(settings.sessions.branch_prefix, "agent/");
        let folder: Settings =
            serde_json::from_str(r#"{"sessions": {"run_in": "folder"}}"#).unwrap();
        assert_eq!(folder.sessions.run_in, RunIn::Folder);
    }

    #[test]
    fn notify_when_follows_whether_coris_is_in_front() {
        assert!(NotifyWhen::Always.allows(true) && NotifyWhen::Always.allows(false));
        assert!(!NotifyWhen::Background.allows(true) && NotifyWhen::Background.allows(false));
        assert!(!NotifyWhen::Never.allows(true) && !NotifyWhen::Never.allows(false));
    }

    #[test]
    fn the_014_keys_have_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.startup.restore_sessions);
        assert!(settings.sessions.remove_after_merge);
        assert!(!settings.notifications.sound);
        assert_eq!(settings.notifications.needs_you, NotifyWhen::Background);
        assert_eq!(settings.notifications.finished, NotifyWhen::Background);
        assert_eq!(settings.notifications.failed, NotifyWhen::Background);
        let failed: NotificationSettings =
            serde_json::from_str(r#"{ "failed": "always", "finished": "never" }"#).unwrap();
        assert_eq!(failed.failed, NotifyWhen::Always);
        assert_eq!(failed.finished, NotifyWhen::Never);
        assert_eq!(settings.updates.channel, UpdateChannel::Stable);
    }

    #[test]
    fn automatic_updates_are_on_by_default_and_a_user_file_turns_them_off() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(settings.updates.auto_check);
        let off: Settings = serde_json::from_str(r#"{"updates": {"auto_check": false}}"#).unwrap();
        assert!(!off.updates.auto_check);
        assert_eq!(off.updates.channel, UpdateChannel::Stable);
    }

    #[test]
    fn update_channel_parses_and_rejects_unknown_values() {
        let settings: Settings =
            serde_json::from_str(r#"{"updates": {"channel": "preview"}}"#).unwrap();
        assert_eq!(settings.updates.channel, UpdateChannel::Preview);
        assert!(
            serde_json::from_str::<Settings>(r#"{"updates": {"channel": "nightly"}}"#).is_err()
        );
    }

    #[test]
    fn the_git_graph_keys_have_defaults_and_parse() {
        let graph = serde_json::from_str::<Settings>("{}").unwrap().git.graph;
        assert_eq!(graph.branches, GraphBranches::All);
        assert!(graph.show_stashes);
        assert!(graph.show_tags);
        assert!(!graph.include_reflog_commits);
        assert!(!graph.first_parent_only);
        for (text, value) in [
            ("current_and_main", GraphBranches::CurrentAndMain),
            ("current", GraphBranches::Current),
        ] {
            let json = format!(r#"{{"git": {{"graph": {{"branches": "{text}"}}}}}}"#);
            let settings: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(settings.git.graph.branches, value);
        }
    }

    #[test]
    fn the_pull_request_keys_default_to_none_and_parse() {
        let pr = serde_json::from_str::<Settings>("{}")
            .unwrap()
            .git
            .pull_request;
        assert_eq!(pr, PullRequestSettings::default());
        assert_eq!(pr.provider, None);
        let settings: Settings = serde_json::from_str(
            r#"{"git": {"pull_request": {"provider": "gitlab", "source": "fork", "destination": "origin", "destination_branch": "develop"}}}"#,
        )
        .unwrap();
        let pr = settings.git.pull_request;
        assert_eq!(pr.provider, Some(PullRequestProvider::GitLab));
        assert_eq!(pr.source.as_deref(), Some("fork"));
        assert_eq!(pr.destination.as_deref(), Some("origin"));
        assert_eq!(pr.destination_branch.as_deref(), Some("develop"));
        let settings: Settings =
            serde_json::from_str(r#"{"git": {"pull_request": {"provider": "github"}}}"#).unwrap();
        assert_eq!(
            settings.git.pull_request.provider,
            Some(PullRequestProvider::GitHub)
        );
        assert!(
            serde_json::from_str::<Settings>(r#"{"git": {"pull_request": {"provider": "gitea"}}}"#)
                .is_err()
        );
    }

    #[test]
    fn font_sizes_default_to_the_design_and_parse() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.editor.font_size.px(), 13);
        assert_eq!(settings.terminal.font_size.px(), 13);
        assert_eq!(settings.chat.font_size.px(), 14);
        let settings: Settings = serde_json::from_str(
            r#"{ "editor": { "font_size": 16 }, "terminal": { "font_size": 12 }, "chat": { "font_size": 15.4 } }"#,
        )
        .unwrap();
        assert_eq!(settings.editor.font_size.px(), 16);
        assert_eq!(settings.terminal.font_size.px(), 12);
        assert_eq!(settings.chat.font_size.px(), 15);
        assert!(
            serde_json::from_str::<Settings>(r#"{ "editor": { "font_size": "big" } }"#).is_err()
        );
    }

    #[test]
    fn a_font_size_out_of_range_is_clamped() {
        let settings: Settings = serde_json::from_str(
            r#"{ "editor": { "font_size": 2 }, "terminal": { "font_size": 400 }, "chat": { "font_size": -5 } }"#,
        )
        .unwrap();
        assert_eq!(settings.editor.font_size.px(), FontSize::MIN);
        assert_eq!(settings.terminal.font_size.px(), FontSize::MAX);
        assert_eq!(settings.chat.font_size.px(), FontSize::MIN);
        assert_eq!(FontSize::new(40), FontSize::new(FontSize::MAX));
        assert_eq!(serde_json::to_value(FontSize::new(20)).unwrap(), 20);
        let wide = |px: f64| AppearanceSize::from(px).px();
        assert_eq!([2., 11.4, 17.5, 400.].map(wide), [11, 11, 18, 18]);
    }

    #[test]
    fn server_can_be_disabled_everywhere_or_per_folder() {
        let settings: Settings = serde_json::from_str(
            r#"{ "lsp": {
                "servers": { "rust-analyzer": { "enabled": false } },
                "folders": {
                    "/api": { "servers": { "taplo": { "enabled": false } } }
                }
            } }"#,
        )
        .unwrap();
        let (api, web) = (Path::new("/api"), Path::new("/web"));
        assert!(!settings.lsp.server_allowed(api, "rust-analyzer"));
        assert!(!settings.lsp.server_allowed(web, "rust-analyzer"));
        // A folder's own switch wins over the one for every folder.
        let on: Settings = serde_json::from_str(
            r#"{ "lsp": {
                "servers": { "taplo": { "enabled": false } },
                "folders": { "/api": { "servers": { "taplo": { "enabled": true } } } }
            } }"#,
        )
        .unwrap();
        assert!(on.lsp.server_allowed(api, "taplo"));
        assert!(!settings.lsp.server_allowed(api, "taplo"));
        assert!(settings.lsp.server_allowed(web, "taplo"));
        assert!(settings.lsp.server_allowed(api, "gopls"));
    }

    #[test]
    fn the_terminal_tabs_are_on_top_unless_a_side_is_named() {
        let side = |json: &str| {
            let settings: Settings = serde_json::from_str(json).unwrap();
            settings.terminal.tabs_location
        };
        assert_eq!(side("{}"), TabsLocation::Top);
        for (name, location) in [
            ("left", TabsLocation::Left),
            ("right", TabsLocation::Right),
            ("top", TabsLocation::Top),
            ("bottom", TabsLocation::Bottom),
        ] {
            let json = format!(r#"{{ "terminal": {{ "tabs_location": "{name}" }} }}"#);
            assert_eq!(side(&json), location);
        }
    }
}
