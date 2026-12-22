//! The Settings tab (`007-settings`): a navigation column and the page of the
//! current section. Agents is built here; General (`general_view`), Git
//! (`git_settings_view`) and Keymap (`keymap_view`) are pages of their own
//! specs; the others read "Not
//! available yet" until theirs are built (research R5).

use std::path::Path;

use coris_agent::adapters::{AdapterInfo, AdapterSource};
use coris_agent::{AgentEntry, redact};
use coris_settings::Scope;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, actions, div,
};

use crate::adapter_updates::{AdapterUpdates, Install, ask_install};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};

actions!(settings, [OpenSettings]);

/// ⌘ , on macOS, Ctrl , elsewhere (research R4).
pub const SETTINGS_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-,"
} else {
    "ctrl-,"
};

/// With no key context, so it works from the editor, the composer and the
/// terminal alike.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(SETTINGS_KEY, OpenSettings, None)]);
}

/// The entries of the navigation, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Agents,
    Permissions,
    /// `051-mcp-servers`.
    McpServers,
    /// `019-lsp`.
    LanguageServers,
    Git,
    Appearance,
    Keymap,
}

impl SettingsSection {
    pub const ALL: [Self; 8] = [
        Self::General,
        Self::Agents,
        Self::McpServers,
        Self::LanguageServers,
        Self::Permissions,
        Self::Git,
        Self::Appearance,
        Self::Keymap,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Agents => "Agents",
            Self::Permissions => "Permissions",
            Self::McpServers => "MCP servers",
            Self::LanguageServers => "Language servers",
            Self::Git => "Git",
            Self::Appearance => "Appearance",
            Self::Keymap => "Keymap",
        }
    }
}

impl Shell {
    /// Opens the Settings tab on General, or brings it to the front as it
    /// was (`037`).
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        if !self.settings_tab {
            self.settings_section = SettingsSection::General;
        }
        self.settings_tab = true;
        self.select_center(CenterTab::Settings, cx);
    }

    /// "Add Agent…" in the agent menus: Settings at Agents (`012` US4).
    pub(crate) fn open_agent_settings(&mut self, cx: &mut Context<Self>) {
        self.open_settings(cx);
        self.settings_section = SettingsSection::Agents;
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_tab = false;
        if self.center == CenterTab::Settings {
            self.center = match self.previous {
                CenterTab::Settings => CenterTab::Chat,
                other => self.live_tab(other, cx),
            };
        }
        self.groups_follow(cx);
        cx.notify();
    }

    pub(crate) fn select_settings_section(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_section = section;
        if section == SettingsSection::General {
            crate::command_link::refresh(cx);
        }
        if section == SettingsSection::Git {
            self.read_git_page(window, cx);
        }
        if section == SettingsSection::McpServers {
            self.probe_unlisted_mcp(cx);
        }
        if section == SettingsSection::LanguageServers {
            self.lsp_read_inventory(cx);
        }
        cx.notify();
    }

    /// The navigation and the current section's page.
    pub(crate) fn settings_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings_section;
        let page = match current {
            SettingsSection::Agents => self.agents_section(cx).into_any_element(),
            SettingsSection::Keymap => self.keymap_page(cx),
            SettingsSection::General => self.general_page(cx),
            SettingsSection::Git => self.git_page(cx),
            SettingsSection::Permissions => self.permissions_page(cx),
            SettingsSection::McpServers => self.mcp_page(cx),
            SettingsSection::LanguageServers => self.lsp_settings_page(cx),
            other => placeholder(other).into_any_element(),
        };
        div()
            .id("settings-view")
            .flex_1()
            .min_h_0()
            .flex()
            .child(nav(current, cx))
            .child(
                div()
                    .id("settings-content")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .py(size(theme::SETTINGS_CONTENT_PADDING_Y))
                    .px(size(theme::SETTINGS_CONTENT_PADDING_X))
                    .flex()
                    .flex_col()
                    .gap(size(theme::SETTINGS_SECTION_GAP))
                    .child(page)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }
}

/// `path` with the home directory written `~`, for the status bar.
pub(crate) fn short_path(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

fn nav(current: SettingsSection, cx: &mut Context<Shell>) -> impl IntoElement {
    div()
        .id("settings-nav")
        .w(size(theme::SETTINGS_NAV_WIDTH))
        .flex_shrink_0()
        .pt(size(theme::SETTINGS_NAV_PADDING_TOP))
        .bg(color(theme::PANEL))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .children(SettingsSection::ALL.map(|section| {
            let is_current = section == current;
            let label = if is_current {
                format!("{} (current)", section.label())
            } else {
                section.label().to_owned()
            };
            div()
                .id(ElementId::Name(
                    format!("settings-nav-{}", section.label().to_lowercase()).into(),
                ))
                .h(size(theme::SETTINGS_NAV_ROW_HEIGHT))
                .flex()
                .items_center()
                .pl(size(theme::SPACE_14))
                .cursor_pointer()
                .text_color(color(if is_current {
                    theme::FOREGROUND_BRIGHT
                } else {
                    theme::MUTED
                }))
                .when(is_current, |row| row.bg(color(theme::SELECTED)))
                .aria_label(label)
                .child(section.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.select_settings_section(section, window, cx)
                }))
                .test_support()
        }))
        .test_support()
}

/// A section's heading and description line.
pub(crate) fn section_head(title: &'static str, description: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .mb(size(theme::SPACE_6))
                .text_size(size(theme::SETTINGS_HEADING_SIZE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(title),
        )
        .child(
            div()
                .line_height(size(theme::SETTINGS_DESCRIPTION_LINE_HEIGHT))
                .text_color(color(theme::MUTED))
                .child(description),
        )
}

fn placeholder(section: SettingsSection) -> impl IntoElement {
    div()
        .id("settings-placeholder")
        .child(section_head(section.label(), "Not available yet"))
        .test_support()
}

impl Shell {
    fn agents_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = Fonts::mono(cx);
        let entries = self.agents.read(cx).registry().entries().to_vec();
        let rows: Vec<AnyElement> = entries
            .iter()
            .map(|entry| {
                let row = agent_row(entry, mono.clone());
                match self.adapter_line(&entry.definition.id, cx) {
                    // The line belongs to the row: the border goes under both.
                    Some(line) => div()
                        .border_b_1()
                        .border_color(color(theme::BORDER))
                        .child(row.border_b_0().test_support())
                        .child(line)
                        .into_any_element(),
                    None => row.test_support().into_any_element(),
                }
            })
            .collect();
        div()
        .id("settings-agents")
        .flex()
        .flex_col()
        .child(section_head(
            "Agents",
            "The chat command starts the agent's ACP adapter. The CLI command runs it in a terminal.",
        ))
        .child(
            div()
                .mt(size(theme::SPACE_12))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::PANEL))
                .overflow_hidden()
                .children(rows),
        )
        .children(self.adapter_check(cx))
        .child(self.draft_agent_row(&entries, cx))
        .child(
            div()
                .id("settings-add-agent")
                .mt(size(theme::SPACE_10))
                .h(size(theme::CONTROL_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .self_start()
                .rounded(size(theme::RADIUS_BUTTON))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .text_size(size(theme::TEXT_SM))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .cursor_pointer()
                .child("+ Add agent")
                .test_support(),
        )
        .test_support()
    }

    /// "Agent for drafts" (`031` R9): the installed chat agents; the first
    /// is the default, which removes the user's choice. A choice that is not
    /// installed any more reads "not installed".
    fn draft_agent_row(&self, entries: &[AgentEntry], cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.settings.resolve_at(Scope::User).chat.draft_agent;
        let installed: Vec<&AgentEntry> = entries.iter().filter(|e| e.acp().is_some()).collect();
        let default = installed
            .first()
            .map(|e| format!("{} (default)", e.definition.name));
        let (label, stale) = match &chosen {
            None => (default.clone().unwrap_or_else(|| "No agent".into()), false),
            Some(id) => match installed.iter().find(|e| e.definition.id == *id) {
                Some(e) => (e.definition.name.clone(), false),
                None => {
                    let name = entries
                        .iter()
                        .find(|e| e.definition.id == *id)
                        .map_or(id.as_str(), |e| e.definition.name.as_str());
                    (format!("{name} not installed"), true)
                }
            },
        };
        let open = self.general.draft_agent_menu;
        let mut options: Vec<(String, Option<String>)> = Vec::new();
        if let Some(default) = default {
            options.push((default, None));
        }
        options.extend(
            installed
                .iter()
                .skip(1)
                .map(|e| (e.definition.name.clone(), Some(e.definition.id.clone()))),
        );
        let control = div()
            .relative()
            .flex_shrink_0()
            .child(
                crate::general_view::dropdown_chip("settings-draft-agent", label.clone())
                    .when(stale, |chip| chip.text_color(color(theme::SUBTLE)))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.general.draft_agent_menu = !this.general.draft_agent_menu;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(gpui_kit::deferred(
                    div()
                        .id("settings-draft-agent-menu")
                        .absolute()
                        .top(size(theme::FIELD_HEIGHT + theme::SPACE_4))
                        .right_0()
                        .w(size(theme::GENERAL_AGENT_MENU_WIDTH))
                        .py(size(theme::MENU_PADDING))
                        .flex()
                        .flex_col()
                        .rounded(size(theme::RADIUS_CARD))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::ELEVATED))
                        .shadow_lg()
                        .occlude()
                        .text_size(size(theme::TEXT_BASE))
                        .children(options.into_iter().map(|(name, id)| {
                            let checked = id == chosen;
                            let key = id.clone().unwrap_or_else(|| "default".into());
                            div()
                                .id(gpui_kit::SharedString::from(format!(
                                    "settings-draft-agent-{key}"
                                )))
                                .h(size(theme::MENU_ITEM_HEIGHT))
                                .px(size(theme::SPACE_12))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|r| r.bg(color(theme::SELECTED)))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .aria_label(name.clone())
                                .aria_selected(checked)
                                .child(div().flex_1().child(name))
                                .child(div().text_color(color(theme::SUCCESS)).child(if checked {
                                    "\u{2713}"
                                } else {
                                    ""
                                }))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.general.draft_agent_menu = false;
                                    let key = "chat.draft_agent";
                                    let result = match &id {
                                        Some(id) => this.settings.write(
                                            Scope::User,
                                            key,
                                            serde_json::Value::String(id.clone()),
                                        ),
                                        None => this.settings.remove(Scope::User, key),
                                    };
                                    this.after_general_write(result, window, cx);
                                }))
                                .test_support()
                        }))
                        .test_support(),
                ))
            });
        div()
            .id("settings-draft-agent-row")
            .mt(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_2))
                    .child(
                        div()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child("Agent for drafts"),
                    )
                    .child(
                        div()
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child("Writes commit messages and pull requests. Runs read only."),
                    ),
            )
            .child(control)
            .test_support()
            .into_any_element()
    }

    /// "Check now" for the adapters, and why the last one failed.
    fn adapter_check(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let model = AdapterUpdates::global(cx)?;
        let (checking, error) = {
            let model = model.read(cx);
            (model.checking, model.check_error.clone())
        };
        Some(
            div()
                .mt(size(theme::SPACE_10))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    chip()
                        .id("adapters-check")
                        .cursor_pointer()
                        .child(if checking {
                            "Checking\u{2026}"
                        } else {
                            "Check now"
                        })
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            model.update(cx, |m, cx| m.check(true, cx))
                        }))
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("for newer adapters of Claude Code and Codex"),
                )
                .children(error.map(|error| {
                    let text = format!("Could not check: {error}");
                    div()
                        .id("adapters-check-error")
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::DANGER))
                        .aria_label(text.clone())
                        .child(text)
                        .test_support()
                }))
                .into_any_element(),
        )
    }

    /// Under a built-in's row: its adapter, a newer release with Update, the
    /// install at work or why it failed, and the way back to the pin.
    fn adapter_line(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let agents = self.agents.read(cx);
        let info = agents.adapter(id)?;
        let npm = agents.has_npm();
        let model = AdapterUpdates::global(cx)?;
        let model = model.read(cx);
        let install = model.install_of(id).cloned();
        let running = matches!(install, Some(Install::Running(_)));
        let offer = model.offer(id, info).filter(|_| !running);
        let mut parts = vec![source_text(info)];
        if let Some(Install::Running(version)) = &install {
            parts.push(format!("Installing {version}\u{2026}"));
        }
        if let Some(version) = &offer {
            parts.push(format!("{version} available"));
            if !npm {
                parts.push("npm not found".to_owned());
            }
        }
        if crate::windows::Windows::agents(cx)
            .iter()
            .any(|a| a.read(cx).is_outdated(id))
        {
            parts.push("Used from the next session".to_owned());
        }
        let back = info
            .above_pin()
            .filter(|_| !running)
            .map(|_| info.pin.clone());
        let text = parts.join(" \u{b7} ");
        let button = |what: &str, label: String, version, back: bool| {
            let id = id.to_owned();
            chip()
                .id(ElementId::Name(format!("adapter-{id}-{what}").into()))
                .child(label)
                .when(!npm, |c| c.text_color(color(theme::SUBTLE)))
                .when(npm, |c| {
                    c.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            let agents = this.agents.clone();
                            let version = coris_agent::adapters::Version::clone(&version);
                            ask_install(&id, version, back, &agents, window, cx);
                        },
                    ))
                })
                .test_support()
        };
        let update = offer.map(|v| button("update", "Update".to_owned(), v, false));
        let pinned = back.map(|v| button("pinned", format!("Use pinned version ({v})"), v, true));
        let error = match install {
            Some(Install::Failed { version, error }) => {
                Some(format!("Could not install {version}:\n{error}"))
            }
            _ => None,
        };
        Some(
            div()
                .px(size(theme::SPACE_14))
                .pb(size(theme::SPACE_10))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(
                            div()
                                .id(ElementId::Name(format!("adapter-{id}").into()))
                                .aria_label(text.clone())
                                .child(text)
                                .test_support(),
                        )
                        .children(update)
                        .children(pinned),
                )
                .children((id == "claude-code").then(|| self.installed_claude_line(cx)))
                .children(error.map(|error| {
                    div()
                        .id(ElementId::Name(format!("adapter-{id}-error").into()))
                        .font_family(Fonts::mono(cx))
                        .text_color(color(theme::DANGER))
                        .aria_label(error.clone())
                        .child(error)
                        .test_support()
                }))
                .into_any_element(),
        )
    }
}

impl Shell {
    /// The switch of `chat.installed_claude_code` and what it does (`062`).
    fn installed_claude_line(&self, cx: &mut Context<Self>) -> Div {
        let on = self
            .settings
            .resolve_at(Scope::User)
            .chat
            .installed_claude_code;
        let text = match (on, self.agents.read(cx).installed_claude("claude-code")) {
            (false, _) => "Off: chat uses the one that comes with the adapter".to_owned(),
            (true, Some(path)) => path.to_owned(),
            (true, None) => "claude not found on your search path; using the one that comes \
                             with the adapter"
                .to_owned(),
        };
        div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(
                crate::lsp_settings_view::switch(on)
                    .id("installed-claude")
                    .aria_label(if on { "On" } else { "Off" })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.set_installed_claude(!on, window, cx)
                    }))
                    .test_support(),
            )
            .child(
                div()
                    .text_color(color(theme::FOREGROUND))
                    .child("Use the Claude Code installed on this computer"),
            )
            .child(
                div()
                    .id("installed-claude-text")
                    .aria_label(text.clone())
                    .child(text)
                    .test_support(),
            )
    }

    fn set_installed_claude(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let key = "chat.installed_claude_code";
        let result = self.settings.write(Scope::User, key, on.into());
        self.after_general_write(result, window, cx);
    }

    /// "Use the adapter's Claude Code" on a session that failed: the option
    /// goes off and the session starts again (`062` US2).
    pub(crate) fn use_adapters_claude(
        &mut self,
        session: &coris_agent::SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_installed_claude(false, window, cx);
        self.session_menu_action(session, crate::sessions::MenuAction::Reconnect, window, cx);
    }
}

/// The chat command as shown: the resolved adapter, else the configured
/// one, with anything that looks like a secret replaced (FR-011).
fn chat_command(entry: &AgentEntry) -> Option<String> {
    let line = match (entry.acp(), &entry.definition.acp) {
        (Some(resolved), _) => std::iter::once(short_path(&resolved.program))
            .chain(resolved.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" "),
        (None, Some(command)) => std::iter::once(command.program.clone())
            .chain(command.args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" "),
        (None, None) => return None,
    };
    let secrets: Vec<String> = entry.definition.env.values().cloned().collect();
    Some(redact(&line, &secrets))
}

/// Where the adapter comes from and its version (`061` US4).
fn source_text(info: &AdapterInfo) -> String {
    match &info.source {
        AdapterSource::Managed(version) => format!("Installed by Coris \u{b7} {version}"),
        AdapterSource::Path(None) => "On your search path".to_owned(),
        AdapterSource::Path(Some(version)) if *version < info.pin => format!(
            "On your search path \u{b7} {version} \u{b7} Older than the version Coris pins ({})",
            info.pin
        ),
        AdapterSource::Path(Some(version)) => {
            format!("On your search path \u{b7} {version}")
        }
        AdapterSource::Npx => format!("Fetched with npx \u{b7} {}", info.pin),
        AdapterSource::Missing => "The adapter is not installed".to_owned(),
    }
}

fn agent_row(entry: &AgentEntry, mono: gpui_kit::SharedString) -> gpui_kit::Stateful<Div> {
    let id = &entry.definition.id;
    let chat = chat_command(entry).unwrap_or_else(|| "\u{2014}".into());
    let cli = entry
        .cli()
        .and_then(Path::file_name)
        .map_or_else(|| "\u{2014}".into(), |n| n.to_string_lossy().into_owned());
    let found = entry.is_found();
    div()
        .id(ElementId::Name(format!("settings-agent-{id}").into()))
        .h(size(theme::AGENT_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_12))
        .px(size(theme::SPACE_14))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .w(size(theme::AGENT_NAME_WIDTH))
                .flex_shrink_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(entry.definition.name.clone()),
        )
        .child({
            let full = chat.clone();
            div()
                .id(ElementId::Name(format!("settings-agent-{id}-chat").into()))
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_family(mono.clone())
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(chat.clone())
                .tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                .child(chat)
                .test_support()
        })
        .child(
            div()
                .w(size(theme::AGENT_CLI_WIDTH))
                .flex_shrink_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .font_family(mono)
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(cli),
        )
        .child(
            div()
                .id(ElementId::Name(format!("settings-agent-{id}-state").into()))
                .w(size(theme::AGENT_STATE_WIDTH))
                .flex_shrink_0()
                .text_color(color(if found { theme::SUCCESS } else { theme::MUTED }))
                .aria_label(if found { "Found" } else { "Not found" })
                .child(if found { "Found" } else { "Not found" })
                .test_support(),
        )
        .child(
            chip()
                .id(ElementId::Name(format!("settings-agent-{id}-edit").into()))
                .cursor_pointer()
                .child("Edit")
                .test_support(),
        )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use coris_agent::testing::Script;
    use coris_project::FsEvent;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, Pixels, TestAppContext, WindowHandle, px};

    use super::*;
    use crate::agent_sessions::Starter;
    use crate::files::tests::{Opened, open_proj};
    use crate::git_panel::tests::{click, label, present, with};

    const AGENTS: &str = r#"{
      // as a user writes it
      "agents": {
        "fake": { "name": "Fake", "acp": { "program": "/bin/sh" }, "cli": { "program": "/bin/sh" } },
        "gone": { "name": "Gone", "acp": { "program": "/no/such/adapter", "args": ["--acp"] } },
        "keyed": {
          "name": "Keyed",
          "acp": { "program": "/bin/sh", "args": ["--api-key", "sk-abcdefghijklmnop", "--token", "hunter22"] },
          "env": { "TOKEN": "hunter22" },
        },
        "long": {
          "name": "Long",
          "acp": { "program": "/bin/sh", "args": ["--one-very-long-option-name", "--another-very-long-option-name", "--and-yet-another-very-long-option-name", "--still-more-options-that-do-not-fit"] },
        },
      },
    }"#;

    /// A folder with `user` as the user settings; the starter records
    /// whether any agent process was asked for.
    fn open(cx: &mut TestAppContext, user: &str) -> (Opened, Rc<Cell<bool>>) {
        let user = user.to_owned();
        let o = open_proj(cx, move |proj| {
            let dir = proj.parent().unwrap().join("user");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("settings.json"), user).unwrap();
        });
        let started = Rc::new(Cell::new(false));
        let flag = started.clone();
        let agents = cx.update(|cx| o.shell.read(cx).agents.clone());
        let user = cx.update(|cx| o.shell.read(cx).settings.agents());
        cx.update(|cx| {
            agents.update(cx, |a, _| {
                a.set_user_agents(user);
                a.starter = Starter::Fake(Rc::new(move |_| {
                    flag.set(true);
                    Script::new()
                }));
            })
        });
        (o, started)
    }

    pub(crate) fn bounds(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        id: &str,
    ) -> gpui_kit::Bounds<Pixels> {
        let id = id.to_owned();
        with(cx, window, |w, _| w.find(id).bounds())
    }

    fn center(cx: &mut TestAppContext, o: &Opened) -> CenterTab {
        cx.update(|cx| o.shell.read(cx).center)
    }

    #[gpui_kit::test]
    fn the_gear_opens_settings_and_hides_the_right_sidebar(cx: &mut TestAppContext) {
        let (o, started) = open(cx, AGENTS);
        assert!(present(cx, o.window, "right-sidebar"));
        assert!(!present(cx, o.window, "center-tab-Settings"));
        click(cx, o.window, "title-settings");
        assert_eq!(center(cx, &o), CenterTab::Settings);
        assert!(present(cx, o.window, "settings-view"));
        assert!(present(cx, o.window, "center-tab-Settings"));
        assert!(!present(cx, o.window, "right-sidebar"));
        // SC-005: nothing was started to fill the page.
        assert!(!started.get());

        // Another tab brings the sidebar back; the Settings tab stays.
        click(cx, o.window, "center-tab-Chat");
        assert!(present(cx, o.window, "right-sidebar"));
        assert!(present(cx, o.window, "center-tab-Settings"));
        click(cx, o.window, "center-tab-Settings");
        assert_eq!(center(cx, &o), CenterTab::Settings);

        // Closing it returns to the tab shown before.
        click(cx, o.window, "center-tab-Settings-close");
        assert_eq!(center(cx, &o), CenterTab::Chat);
        assert!(!present(cx, o.window, "center-tab-Settings"));
        assert!(present(cx, o.window, "right-sidebar"));

        // ⌘W closes it as well.
        click(cx, o.window, "title-settings");
        cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
        assert_eq!(center(cx, &o), CenterTab::Chat);
        assert!(!present(cx, o.window, "center-tab-Settings"));
    }

    #[gpui_kit::test]
    fn the_key_opens_settings_from_the_editor(cx: &mut TestAppContext) {
        let (o, _) = open(cx, AGENTS);
        let file = o.proj().join("a.txt");
        std::fs::write(&file, "text\n").unwrap();
        let shell = o.shell.clone();
        cx.update_window(o.window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file(file, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert!(matches!(center(cx, &o), CenterTab::File(_)));
        with(cx, o.window, |w, cx| w.press(SETTINGS_KEY, cx));
        cx.run_until_parked();
        assert_eq!(center(cx, &o), CenterTab::Settings);
    }

    #[gpui_kit::test]
    fn the_navigation_marks_the_current_entry_and_opens_its_page(cx: &mut TestAppContext) {
        let (o, _) = open(cx, AGENTS);
        click(cx, o.window, "title-settings");
        let nav = bounds(cx, o.window, "settings-nav");
        assert_eq!(nav.size.width, px(theme::SETTINGS_NAV_WIDTH));
        for section in SettingsSection::ALL {
            let id = format!("settings-nav-{}", section.label().to_lowercase());
            assert_eq!(
                bounds(cx, o.window, &id).size.height,
                px(theme::SETTINGS_NAV_ROW_HEIGHT)
            );
        }
        // General is the page that opens first (`037`), with its page (`014`).
        assert_eq!(
            label(cx, o.window, "settings-nav-general"),
            "General (current)"
        );
        assert_eq!(label(cx, o.window, "settings-nav-agents"), "Agents");
        assert!(present(cx, o.window, "general-page"));
        assert!(!present(cx, o.window, "settings-agents"));
        // Reopened after closing, it is on General again.
        click(cx, o.window, "settings-nav-agents");
        click(cx, o.window, "center-tab-Settings-close");
        click(cx, o.window, "title-settings");
        assert!(present(cx, o.window, "general-page"));
        // Permissions has its page (`015`).
        click(cx, o.window, "settings-nav-permissions");
        assert!(present(cx, o.window, "perm-page"));
        let id = "settings-nav-appearance";
        click(cx, o.window, id);
        assert!(label(cx, o.window, id).ends_with("(current)"));
        assert!(present(cx, o.window, "settings-placeholder"));
        assert!(!present(cx, o.window, "settings-agents"));
        // Git has its page (`026`), between Permissions and Appearance.
        let y = |cx: &mut TestAppContext, id: &str| bounds(cx, o.window, id).origin.y;
        let git = y(cx, "settings-nav-git");
        assert!(y(cx, "settings-nav-permissions") < git);
        assert!(git < y(cx, "settings-nav-appearance"));
        click(cx, o.window, "settings-nav-git");
        assert!(present(cx, o.window, "git-page"));
        assert!(!present(cx, o.window, "settings-placeholder"));
        // Keymap has its page (`017`).
        click(cx, o.window, "settings-nav-keymap");
        assert!(present(cx, o.window, "keymap-page"));
        assert!(!present(cx, o.window, "settings-placeholder"));
        click(cx, o.window, "settings-nav-agents");
        assert!(present(cx, o.window, "settings-agents"));
        assert!(!present(cx, o.window, "settings-placeholder"));
    }

    #[gpui_kit::test]
    fn the_status_bar_says_settings_and_where_a_change_was_saved(cx: &mut TestAppContext) {
        let (o, _) = open(cx, AGENTS);
        assert!(!present(cx, o.window, "status-settings"));
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
        assert!(present(cx, o.window, "status-settings"));
        assert!(!present(cx, o.window, "status-saved"));
        assert!(!present(cx, o.window, "status-branch"));

        let written = cx.update(|cx| {
            o.shell.update(cx, |shell, cx| {
                let path = shell
                    .settings
                    .write(
                        coris_settings::Scope::User,
                        "files.hide_ignored",
                        false.into(),
                    )
                    .unwrap();
                cx.notify();
                path
            })
        });
        let text = label(cx, o.window, "status-saved");
        assert_eq!(text, format!("Saved to {}", short_path(&written)));
        // The user's comment is still in the file.
        let file = std::fs::read_to_string(&written).unwrap();
        assert!(file.contains("// as a user writes it"));
    }

    #[gpui_kit::test]
    fn the_agents_table_lists_the_registry(cx: &mut TestAppContext) {
        let (o, started) = open(cx, AGENTS);
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
        assert_eq!(label(cx, o.window, "settings-agent-fake-state"), "Found");
        assert_eq!(label(cx, o.window, "settings-agent-fake-chat"), "/bin/sh");
        assert_eq!(
            label(cx, o.window, "settings-agent-gone-state"),
            "Not found"
        );
        assert_eq!(
            label(cx, o.window, "settings-agent-gone-chat"),
            "/no/such/adapter --acp"
        );
        for id in ["fake", "gone", "keyed", "long"] {
            let row = bounds(cx, o.window, &format!("settings-agent-{id}"));
            assert_eq!(row.size.height, px(theme::AGENT_ROW_HEIGHT), "{id}");
        }
        // A long command is cut in its cell; the label holds all of it.
        let long = label(cx, o.window, "settings-agent-long-chat");
        assert!(long.ends_with("--still-more-options-that-do-not-fit"));
        let cell = bounds(cx, o.window, "settings-agent-long-chat");
        let row = bounds(cx, o.window, "settings-agent-long");
        assert!(cell.right() < row.right());

        // FR-011: no token reaches the screen.
        let keyed = label(cx, o.window, "settings-agent-keyed-chat");
        assert!(!keyed.contains("sk-abcdefghijklmnop"), "{keyed}");
        assert!(!keyed.contains("hunter22"), "{keyed}");
        assert!(keyed.contains("\u{2039}redacted\u{203a}"));

        // Edit and + Add agent render and do nothing (FR-005).
        click(cx, o.window, "settings-agent-fake-edit");
        click(cx, o.window, "settings-add-agent");
        assert_eq!(center(cx, &o), CenterTab::Settings);
        assert!(present(cx, o.window, "settings-agents"));
        assert!(!started.get());
    }

    #[gpui_kit::test]
    fn the_table_follows_a_change_to_the_user_settings(cx: &mut TestAppContext) {
        let (o, _) = open(cx, AGENTS);
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-agents");
        assert!(present(cx, o.window, "settings-agent-gone"));
        let file = cx.update(|cx| o.shell.read(cx).settings.watched_files()[0].clone());
        std::fs::write(
            &file,
            r#"{ "agents": { "fake": { "name": "Fake", "acp": { "program": "/bin/sh" } } } }"#,
        )
        .unwrap();
        let dir = file.parent().unwrap().to_path_buf();
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(dir));
        assert!(!present(cx, o.window, "settings-agent-gone"));
        assert!(present(cx, o.window, "settings-agent-fake"));
    }
}
