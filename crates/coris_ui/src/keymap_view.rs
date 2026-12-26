//! The Keymap page of Settings (`017-settings-keymap`): every command a user
//! can run, with its keys, When and Source, search by name or keys, the
//! All / Changed / Conflicts filter, recording, conflicts and Reset. The
//! window's bindings are the base keymap ("VS Code", the bindings every
//! module makes at start, research R4) with `keymap.json` applied over it.
//! Resolving, conflicts, filters and the file live in
//! `coris_settings::keymap`; this module holds the catalogue, GPUI's side
//! and the page.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use coris_settings::keymap::{
    self, DefaultBinding, Filter, KeymapEntry, Query, Row, Skipped, Source,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _, FontWeight,
    Global, InteractiveElement as _, IntoElement, KeyBinding, KeyBindingContextPredicate,
    Keystroke, OperatingSystem, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, TestSupportExt as _, Window, div,
};

use crate::icons::{Codicon, codicon};
use crate::settings_view::SettingsSection;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};

/// The groups of the table, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeymapGroup {
    General,
    Sessions,
    FilesSearch,
    Git,
    Editor,
    Terminal,
}

impl KeymapGroup {
    const ALL: [Self; 6] = [
        Self::General,
        Self::Sessions,
        Self::FilesSearch,
        Self::Git,
        Self::Editor,
        Self::Terminal,
    ];

    fn heading(self) -> &'static str {
        match self {
            Self::General => "GENERAL",
            Self::Sessions => "SESSIONS AND AGENTS",
            Self::FilesSearch => "FILES AND SEARCH",
            Self::Git => "GIT",
            Self::Editor => "EDITOR",
            Self::Terminal => "TERMINAL",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Sessions => "sessions",
            Self::FilesSearch => "files",
            Self::Git => "git",
            Self::Editor => "editor",
            Self::Terminal => "terminal",
        }
    }
}

/// A command the page lists (research R10).
pub struct CatalogueAction {
    /// The GPUI action name, as `keymap.json` writes it.
    pub action: &'static str,
    pub label: &'static str,
    pub group: KeymapGroup,
}

const fn entry(action: &'static str, label: &'static str, group: KeymapGroup) -> CatalogueAction {
    CatalogueAction {
        action,
        label,
        group,
    }
}

/// Every command a user can run, in table order. Navigation keys of menus
/// and popups are not listed (Clarification Q5).
pub const CATALOGUE: &[CatalogueAction] = {
    use KeymapGroup::*;
    &[
        entry("palette::TogglePalette", "Open Command Palette", General),
        entry("palette::OpenCommands", "Show All Commands", General),
        entry(
            "palette::OpenRecent",
            "Open Recent Folders and Workspaces",
            General,
        ),
        entry(
            "palette::GoToSymbolInEditor",
            "Go to Symbol in Editor",
            General,
        ),
        entry(
            "menu::GoToSymbolInWorkspace",
            "Go to Symbol in Workspace",
            General,
        ),
        entry("palette::GoBack", "Go Back", General),
        entry("palette::GoForward", "Go Forward", General),
        entry("settings::OpenSettings", "Open Settings", General),
        entry("theme::SelectTheme", "Select Color Theme", General),
        entry("menu::CloseWindow", "Close Window", General),
        entry(
            "shell::ToggleSessionsSidebar",
            "Toggle Sessions Sidebar",
            General,
        ),
        entry("shell::ToggleRightSidebar", "Toggle Right Sidebar", General),
        entry("split::SplitRight", "Split Right", General),
        entry("menu::ShowTests", "Show Tests", General),
        entry("tests::RunAllTests", "Run All Tests", General),
        entry("tests::RunFailedTests", "Run Failed Tests", General),
        entry("tests::RunLastTests", "Run Last Test Again", General),
        entry(
            "tests::RunTestsAfterEachTurn",
            "Run Tests After Each Turn\u{2026}",
            General,
        ),
        entry("agent::NewSession", "New Session", Sessions),
        entry("agent::StopTurn", "Stop Turn", Sessions),
        entry("menu::OpenSideChat", "Open Side Chat", Sessions),
        entry(
            "agent::NextWaitingSession",
            "Go to Next Waiting Session",
            Sessions,
        ),
        entry("composer::NextMode", "Next Mode", Sessions),
        entry("composer::SteerSend", "Steer the Running Turn", Sessions),
        entry("composer::SendAndFollow", "Send and Follow", Sessions),
        entry("agent::KeepAgentHunk", "Keep Agent Change", Sessions),
        entry("agent::RejectAgentHunk", "Reject Agent Change", Sessions),
        entry("agent::NextAgentChange", "Next Agent Change", Sessions),
        entry(
            "agent::PreviousAgentChange",
            "Previous Agent Change",
            Sessions,
        ),
        entry("palette::GoToFile", "Go to File", FilesSearch),
        entry("menu::NewFile", "New File", FilesSearch),
        entry("menu::OpenFile", "Open File", FilesSearch),
        entry("search::FindInWorkspace", "Find in Workspace", FilesSearch),
        entry("menu::ReplaceInFiles", "Replace in Files", FilesSearch),
        entry("search::ReplaceAll", "Replace All", FilesSearch),
        entry(
            "search::ReplaceSelected",
            "Replace the Selected Row",
            FilesSearch,
        ),
        entry(
            "search::DismissSelected",
            "Dismiss the Selected Row",
            FilesSearch,
        ),
        entry(
            "search::UndoFilesChange",
            "Undo Last Change in Files",
            FilesSearch,
        ),
        entry(
            "search::NewSearchEditor",
            "Open New Search Editor",
            FilesSearch,
        ),
        entry(
            "search::OpenResultsInEditor",
            "Open Search Results in Editor",
            FilesSearch,
        ),
        entry(
            "search::SendResultsToAgent",
            "Send Search Results to Agent",
            FilesSearch,
        ),
        entry("search::NextMatch", "Next Match", FilesSearch),
        entry("search::PreviousMatch", "Previous Match", FilesSearch),
        entry("graph::ShowGraph", "Show Git Graph", Git),
        entry("graph::FindInGraph", "Find in Graph", Git),
        entry("git_panel::Commit", "Commit Staged Changes", Git),
        entry("editor::Save", "Save", Editor),
        entry("menu::SaveAs", "Save As", Editor),
        entry("menu::SaveAll", "Save All", Editor),
        entry(
            "menu::SaveWithoutFormatting",
            "Save without Formatting",
            Editor,
        ),
        entry("menu::ToggleAutoSave", "Toggle Auto Save", Editor),
        entry("menu::RevertFile", "Revert File", Editor),
        entry("editor::CloseTab", "Close Tab", Editor),
        entry("editor::ToggleWordWrap", "Toggle Word Wrap", Editor),
        entry(
            "menu::ToggleRenderWhitespace",
            "Toggle Render Whitespace",
            Editor,
        ),
        entry("menu::ToggleLineComment", "Toggle Line Comment", Editor),
        entry("menu::ToggleBlockComment", "Toggle Block Comment", Editor),
        entry("menu::MoveLineUp", "Move Line Up", Editor),
        entry("menu::MoveLineDown", "Move Line Down", Editor),
        entry("menu::CopyLineUp", "Copy Line Up", Editor),
        entry("menu::CopyLineDown", "Copy Line Down", Editor),
        entry("menu::DuplicateSelection", "Duplicate Selection", Editor),
        entry("menu::ExpandSelection", "Expand Selection", Editor),
        entry("menu::ShrinkSelection", "Shrink Selection", Editor),
        entry("menu::AddCursorAbove", "Add Cursor Above", Editor),
        entry("menu::AddCursorBelow", "Add Cursor Below", Editor),
        entry(
            "menu::AddCursorsToLineEnds",
            "Add Cursors to Line Ends",
            Editor,
        ),
        entry("menu::AddNextOccurrence", "Add Next Occurrence", Editor),
        entry(
            "menu::SelectAllOccurrences",
            "Select All Occurrences",
            Editor,
        ),
        entry("menu::GoToLine", "Go to Line", Editor),
        entry("menu::GoToBracket", "Go to Bracket", Editor),
        entry("menu::LastEditLocation", "Go to Last Edit Location", Editor),
        entry("menu::NextChange", "Go to Next Change", Editor),
        entry("menu::PreviousChange", "Go to Previous Change", Editor),
        entry("menu::NextProblem", "Go to Next Problem", Editor),
        entry("menu::PreviousProblem", "Go to Previous Problem", Editor),
        entry("editor::QuickFix", "Quick Fix", Editor),
        entry("editor::Refactor", "Refactor", Editor),
        entry("editor::RenameSymbol", "Rename Symbol", Editor),
        entry("editor::ParameterHints", "Parameter Hints", Editor),
        entry("menu::FormatDocument", "Format Document", Editor),
        entry("menu::FormatSelection", "Format Selection", Editor),
        entry("input::ShowHover", "Show Hover", Editor),
        entry("input::ShowCompletions", "Show Completions", Editor),
        entry("menu::GoToDefinition", "Go to Definition", Editor),
        entry("menu::PeekDefinition", "Peek Definition", Editor),
        entry("menu::GoToTypeDefinition", "Go to Type Definition", Editor),
        entry("menu::GoToImplementations", "Go to Implementations", Editor),
        entry("menu::GoToReferences", "Find All References", Editor),
        entry("menu::PeekReferences", "Peek References", Editor),
        entry("menu::ShowCallHierarchy", "Show Call Hierarchy", Editor),
        entry(
            "menu::FindAllImplementations",
            "Find All Implementations",
            Editor,
        ),
        entry("agent::AddFileToChat", "Add File to Chat", Editor),
        entry("agent::AddSelectionToChat", "Add Selection to Chat", Editor),
        entry("agent::ExplainSelection", "Explain", Editor),
        entry("tests::RunTestAtCursor", "Run Test at Cursor", Editor),
        entry("tests::RunTestsInFile", "Run Tests in File", Editor),
        entry("editor::ToggleFileBlame", "Toggle File Blame", Editor),
        entry(
            "editor::ToggleMarkdownPreview",
            "Toggle Markdown Preview",
            Editor,
        ),
        entry("terminals::ShowTerminal", "Show Terminal", Terminal),
        entry("terminals::NewTerminal", "New Terminal", Terminal),
        entry("menu::SplitTerminal", "Split Terminal", Terminal),
        entry(
            "terminals::FocusPreviousTerminal",
            "Focus Previous Terminal",
            Terminal,
        ),
        entry(
            "terminals::FocusNextTerminal",
            "Focus Next Terminal",
            Terminal,
        ),
        entry("menu::RunSelectedText", "Run Selected Text", Terminal),
        entry("menu::RunActiveFile", "Run Active File", Terminal),
        entry("menu::ClearTerminal", "Clear Active Terminal", Terminal),
        entry("menu::KillTerminal", "Kill Terminal", Terminal),
        entry("terminal::Find", "Find", Terminal),
        entry("terminal::Copy", "Copy", Terminal),
        entry("terminal::Paste", "Paste", Terminal),
        entry("terminal::Clear", "Clear", Terminal),
        entry("terminal::ScrollPageUp", "Scroll Page Up", Terminal),
        entry("terminal::ScrollPageDown", "Scroll Page Down", Terminal),
        entry("terminal::ScrollToTop", "Scroll to Top", Terminal),
        entry("terminal::ScrollToBottom", "Scroll to Bottom", Terminal),
    ]
};

/// The window's bindings as the modules make them: the base keymap.
struct KeymapBase(Vec<KeyBinding>);

impl Global for KeymapBase {}

/// Runs after every other `init`: what is bound by then is the base keymap.
pub fn init(cx: &mut App) {
    let base = cx.key_bindings().borrow().bindings().cloned().collect();
    cx.set_global(KeymapBase(base));
}

fn os() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else {
        OperatingSystem::Linux
    }
}

fn keys_of(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|k| k.inner().unparse(os()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Each catalogue action as the base binds it: its last binding there.
pub(crate) fn default_bindings(cx: &App) -> Vec<DefaultBinding> {
    let base = &cx.global::<KeymapBase>().0;
    CATALOGUE
        .iter()
        .map(|item| {
            let binding = base.iter().rev().find(|b| b.action().name() == item.action);
            DefaultBinding {
                action: item.action.to_owned(),
                keys: binding.map(keys_of),
                when: binding.and_then(|b| b.predicate()).map(|p| p.to_string()),
            }
        })
        .collect()
}

/// The When column's phrase for a key context (contracts/ui.md).
fn when_label(when: Option<&str>) -> String {
    match when {
        None | Some("Shell") => String::new(),
        Some("Terminal") => "terminal focused".into(),
        Some(crate::theme_picker::CONTEXT) => "terminal not focused".into(),
        Some(crate::terminals::SPLIT_CONTEXT) => "split terminal focused".into(),
        Some("GitPanel") => "changes focused".into(),
        Some("GitGraph") => "git graph focused".into(),
        Some("InteractiveRebase") => "rebase focused".into(),
        Some(crate::edit_commands::CONTEXT) => "file editor focused".into(),
        Some("Composer > Input") => "composer focused".into(),
        Some(other) => other.into(),
    }
}

fn label_of(action: &str) -> &'static str {
    CATALOGUE
        .iter()
        .find(|c| c.action == action)
        .map_or("", |c| c.label)
}

fn element_id(prefix: &str, action: &str) -> String {
    format!("{prefix}-{}", action.replace("::", "-"))
}

/// How long the first step of a recording waits for a second (GPUI's chord
/// timeout).
const CHORD_WAIT: Duration = Duration::from_secs(1);

/// A row being recorded (data-model.md Recording).
pub struct Recording {
    action: String,
    first: Option<String>,
    _timer: Option<Task<()>>,
}

/// The page's state, kept by the shell.
#[derive(Default)]
pub struct KeymapPage {
    /// `keymap.json` as last read or written.
    pub user: Vec<KeymapEntry>,
    /// Entries the file reading skipped.
    read_skipped: Vec<Skipped>,
    /// Those, and the entries GPUI could not bind.
    pub skipped: Vec<Skipped>,
    pub filter: Filter,
    search: Option<Entity<InputState>>,
    /// A combination pressed in the search field.
    keys_query: Option<String>,
    pub recording: Option<Recording>,
    /// Written in this window, for the status bar.
    pub written: Option<PathBuf>,
    subscriptions: Vec<Subscription>,
}

impl Shell {
    /// `keymap.json`, next to the user `settings.json`.
    pub(crate) fn keymap_file(&self) -> PathBuf {
        let user = self.settings.user_file();
        user.parent()
            .map_or_else(|| PathBuf::from("keymap.json"), |d| d.join("keymap.json"))
    }

    /// Reads `keymap.json`, applies it, and sets up the page's search field
    /// and its key interceptor.
    pub(crate) fn init_keymap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search actions or press keys"));
        let typed = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.keymap.keys_query = None;
                cx.notify();
            }
        });
        let shell = cx.entity().downgrade();
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            let keystroke = event.keystroke.clone();
            shell
                .update(cx, |this, cx| {
                    if this.on_keymap_keystroke(&keystroke, window, cx) {
                        cx.stop_propagation();
                    }
                })
                .ok();
        });
        self.keymap.search = Some(search);
        self.keymap.subscriptions = vec![typed, intercept];
        self.reload_keymap(cx);
    }

    /// Reads `keymap.json` again and applies it.
    pub(crate) fn reload_keymap(&mut self, cx: &mut Context<Self>) {
        let (user, skipped) = keymap::read_keymap(&self.keymap_file());
        self.keymap.user = user;
        self.keymap.read_skipped = skipped;
        self.apply_keymap(cx);
    }

    /// The base bindings, minus those of rebound actions, then the user's in
    /// file order, so an equally specific user binding wins (FR-011).
    fn apply_keymap(&mut self, cx: &mut Context<Self>) {
        let base = cx.global::<KeymapBase>().0.clone();
        // A file entry's position: the ones before it that did not parse
        // were skipped.
        let read_skips: Vec<usize> = self.keymap.read_skipped.iter().map(|s| s.index).collect();
        self.keymap.skipped = self.keymap.read_skipped.clone();
        let mut index = 0;
        let mut bindings = Vec::new();
        let mut rebound = HashSet::new();
        for entry in &self.keymap.user {
            index += 1;
            while read_skips.contains(&index) {
                index += 1;
            }
            let action = match cx.build_action(&entry.action, None) {
                Ok(action) => action,
                Err(_) => {
                    self.keymap.skipped.push(Skipped {
                        index,
                        reason: format!("unknown action {}", entry.action),
                    });
                    continue;
                }
            };
            let predicate = match entry.when.as_deref().map(KeyBindingContextPredicate::parse) {
                Some(Ok(p)) => Some(p.into()),
                Some(Err(_)) => {
                    self.keymap.skipped.push(Skipped {
                        index,
                        reason: format!(
                            "unreadable context {}",
                            entry.when.as_deref().unwrap_or("")
                        ),
                    });
                    continue;
                }
                None => None,
            };
            match KeyBinding::load(&entry.keys, action, predicate, false, None, cx) {
                Ok(binding) => {
                    rebound.insert(entry.action.clone());
                    bindings.push(binding);
                }
                Err(_) => self.keymap.skipped.push(Skipped {
                    index,
                    reason: format!("unreadable keys {}", entry.keys),
                }),
            }
        }
        self.keymap.skipped.sort_by_key(|s| s.index);
        cx.clear_key_bindings();
        cx.bind_keys(
            base.into_iter()
                .filter(|b| !rebound.contains(b.action().name())),
        );
        cx.bind_keys(bindings);
        cx.notify();
    }

    fn keymap_rows(&self, cx: &App) -> Vec<Row> {
        keymap::resolve(&default_bindings(cx), &self.keymap.user)
    }

    fn keymap_showing(&self) -> bool {
        self.center == CenterTab::Settings && self.settings_section == SettingsSection::Keymap
    }

    /// The key interceptor: recording takes every key; the focused search
    /// field takes combinations with Ctrl, Alt or ⌘. True when consumed.
    fn on_keymap_keystroke(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.keymap.recording.is_some() {
            if !self.keymap_showing() {
                self.keymap.recording = None;
                return false;
            }
            self.record_keystroke(keystroke, cx);
            return true;
        }
        let m = &keystroke.modifiers;
        let combination = (m.control || m.alt || m.platform) && !keystroke.is_modifier_key();
        let searching = self
            .keymap
            .search
            .as_ref()
            .is_some_and(|s| s.read(cx).focus_handle(cx).is_focused(window));
        if combination && searching && self.keymap_showing() {
            self.keymap.keys_query = Some(keystroke.unparse(os()));
            cx.notify();
            return true;
        }
        false
    }

    pub(crate) fn start_recording(&mut self, action: &str, cx: &mut Context<Self>) {
        self.keymap.recording = Some(Recording {
            action: action.to_owned(),
            first: None,
            _timer: None,
        });
        cx.notify();
    }

    fn record_keystroke(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        if keystroke.is_modifier_key() {
            return;
        }
        let keys = keystroke.unparse(os());
        if keys == "escape" {
            self.keymap.recording = None;
            cx.notify();
            return;
        }
        let Some(recording) = &mut self.keymap.recording else {
            return;
        };
        match recording.first.take() {
            Some(first) => {
                let action = recording.action.clone();
                self.keymap.recording = None;
                self.set_keymap_binding(&action, &format!("{first} {keys}"), cx);
            }
            None => {
                recording.first = Some(keys);
                recording._timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(CHORD_WAIT).await;
                    this.update(cx, |this, cx| this.finish_single(cx)).ok();
                }));
                cx.notify();
            }
        }
    }

    /// No second step came: the first combination is the binding.
    fn finish_single(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = self.keymap.recording.take() else {
            return;
        };
        match recording.first {
            Some(first) => self.set_keymap_binding(&recording.action, &first, cx),
            None => self.keymap.recording = Some(recording),
        }
    }

    fn set_keymap_binding(&mut self, action: &str, keys: &str, cx: &mut Context<Self>) {
        let defaults = default_bindings(cx);
        let default = defaults.iter().find(|d| d.action == action);
        let when = default.and_then(|d| d.when.clone());
        let entries = keymap::set_binding(
            &self.keymap.user,
            action,
            keys,
            when.as_deref(),
            (
                default.and_then(|d| d.keys.as_deref()),
                default.and_then(|d| d.when.as_deref()),
            ),
        );
        self.save_keymap(entries, cx);
    }

    fn reset_keymap_binding(&mut self, action: &str, cx: &mut Context<Self>) {
        let entries = keymap::reset(&self.keymap.user, action);
        self.save_keymap(entries, cx);
    }

    /// Writes `entries` as `keymap.json` and applies them.
    fn save_keymap(&mut self, entries: Vec<KeymapEntry>, cx: &mut Context<Self>) {
        let path = self.keymap_file();
        if let Err(e) = keymap::write_keymap(&path, &entries) {
            self.error_toast(format!("Keymap not saved: {e}"), cx);
        } else {
            self.keymap.written = Some(path);
        }
        self.keymap.user = entries;
        self.keymap.read_skipped.clear();
        self.apply_keymap(cx);
    }

    /// Opens `keymap.json` in an editor tab, created as `[]` when missing.
    fn open_keymap_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.keymap_file();
        if !path.exists() {
            let made = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, "[]\n"));
            if let Err(e) = made {
                let text = format!("Keymap not created: {e}");
                crate::toast::show(crate::toast::Toast::error(text), window, cx);
                return;
            }
        }
        self.open_file(path, window, cx);
    }

    /// The Keymap page.
    pub(crate) fn keymap_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.keymap_rows(cx);
        let labels: Vec<&str> = rows.iter().map(|r| label_of(&r.action)).collect();
        let query = match &self.keymap.keys_query {
            Some(keys) => Query::Keys(keys.clone()),
            None => Query::Text(
                self.keymap
                    .search
                    .as_ref()
                    .map(|s| s.read(cx).value().to_string())
                    .unwrap_or_default(),
            ),
        };
        let shown: HashSet<usize> = keymap::filter_rows(&rows, &labels, self.keymap.filter, &query)
            .into_iter()
            .collect();
        let (changed, conflicts) = keymap::counts(&rows);
        let mac = cfg!(target_os = "macos");
        let mono = cx.global::<Fonts>().mono.clone();

        let mut table = div()
            .id("keymap-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for group in KeymapGroup::ALL {
            table = table.child(group_row(group));
            for (i, row) in rows.iter().enumerate() {
                let item = &CATALOGUE[i];
                if item.group != group || !shown.contains(&i) {
                    continue;
                }
                let recording = self
                    .keymap
                    .recording
                    .as_ref()
                    .is_some_and(|r| r.action == row.action);
                table = table.child(action_row(row, item.label, recording, mac, &mono, cx));
            }
        }

        let conflict_word = if conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        let footer = format!(
            "{} actions · {changed} changed from the base keymap · {conflicts} {conflict_word}. \
             A conflict is two actions on the same keys in overlapping contexts; the more specific “When” wins.",
            rows.len()
        );
        div()
            .id("keymap-page")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(size(theme::KEYMAP_GAP))
            .child(scope_line())
            .child(crate::settings_view::section_head(
                "Keymap",
                "Click a binding to record a new one. Keys are shown for Linux; on macOS Ctrl is ⌘ and Alt is ⌥.",
            ))
            .child(self.keymap_toolbar(changed, conflicts, mac, &mono, cx))
            .children(self.keymap.skipped.iter().map(|s| {
                let text = if s.index == 0 {
                    format!("Skipped keymap.json: {}", s.reason)
                } else {
                    format!("Skipped entry {}: {}", s.index, s.reason)
                };
                div()
                    .id(format!("keymap-skipped-{}", s.index))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
            }))
            .child(
                div()
                    .id("keymap-table")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .rounded(size(theme::RADIUS_CARD))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::PANEL))
                    .overflow_hidden()
                    .child(header_row())
                    .child(table)
                    .test_support(),
            )
            .child(
                div()
                    .id("keymap-footer")
                    .flex_shrink_0()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(footer.clone())
                    .child(footer)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }

    fn keymap_toolbar(
        &self,
        changed: usize,
        conflicts: usize,
        mac: bool,
        mono: &gpui_kit::SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut field = div()
            .id("keymap-search")
            .w(size(theme::KEYMAP_SEARCH_WIDTH))
            .h(size(theme::CONTROL_HEIGHT))
            .min_w_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .px(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN))
            .border_1()
            .border_color(color(theme::BORDER))
            .text_size(theme::text(theme::TEXT_BASE))
            .child(codicon(
                Codicon::Search,
                theme::KEYMAP_SEARCH_ICON,
                theme::SUBTLE,
            ));
        if let Some(keys) = &self.keymap.keys_query {
            field = field.child(
                div()
                    .id("keymap-search-keys")
                    .child(key_caps(keys, mac, mono))
                    .test_support(),
            );
        }
        if let Some(search) = &self.keymap.search {
            field = field.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(search).appearance(false).px_0()),
            );
        }
        let segment = |filter: Filter,
                       id: &'static str,
                       text: String,
                       first: bool,
                       cx: &mut Context<Self>| {
            let active = self.keymap.filter == filter;
            div()
                .id(id)
                .h(theme::room(theme::KEYMAP_SEGMENT_HEIGHT, theme::TEXT_SM))
                .px(size(theme::SPACE_10))
                .flex()
                .items_center()
                .text_size(theme::text(theme::TEXT_SM))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(!first, |s| {
                    s.border_l_1().border_color(color(theme::BORDER_STRONG))
                })
                .when(active, |s| {
                    s.bg(color(theme::SELECTED))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                })
                .when(!active, |s| s.text_color(color(theme::MUTED)))
                .aria_label(text.clone())
                .child(text)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.keymap.filter = filter;
                    cx.notify();
                }))
                .test_support()
        };
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_12))
            .child(field.test_support())
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .overflow_hidden()
                    .child(segment(
                        Filter::All,
                        "keymap-filter-all",
                        "All".into(),
                        true,
                        cx,
                    ))
                    .child(segment(
                        Filter::Changed,
                        "keymap-filter-changed",
                        format!("Changed · {changed}"),
                        false,
                        cx,
                    ))
                    .child(segment(
                        Filter::Conflicts,
                        "keymap-filter-conflicts",
                        format!("Conflicts · {conflicts}"),
                        false,
                        cx,
                    )),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("Base keymap"),
            )
            .child(
                chip()
                    .id("keymap-base")
                    .h(size(theme::FIELD_HEIGHT))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("VS Code")
                    .child(div().text_color(color(theme::MUTED)).child("▾"))
                    .test_support(),
            )
            .child(
                div()
                    .id("keymap-open-file")
                    .h(size(theme::CONTROL_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .rounded(size(theme::RADIUS_BUTTON))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::ELEVATED))
                    .text_size(theme::text(theme::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .cursor_pointer()
                    .child("Open keymap.json")
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.open_keymap_file(window, cx)
                    }))
                    .test_support(),
            )
    }
}

pub(crate) fn scope_line() -> impl IntoElement {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("Editing"),
        )
        .child(
            chip()
                .h(size(theme::FIELD_HEIGHT))
                .border_color(color(theme::PRIMARY))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("User"),
        )
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("These settings belong to you and apply in every workspace."),
        )
}

/// The columns after the action: Keybinding (the rest), When, Source, last.
fn columns(
    action: impl IntoElement,
    keys: impl IntoElement,
    when: impl IntoElement,
    source: impl IntoElement,
    last: impl IntoElement,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_12))
        .px(size(theme::SPACE_14))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .w(size(theme::KEYMAP_ACTION_WIDTH))
                .flex_shrink_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(action),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(keys),
        )
        .child(
            div()
                .w(size(theme::KEYMAP_WHEN_WIDTH))
                .flex_shrink_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(when),
        )
        .child(
            div()
                .w(size(theme::KEYMAP_SOURCE_WIDTH))
                .flex_shrink_0()
                .child(source),
        )
        .child(
            div()
                .w(size(theme::KEYMAP_LAST_WIDTH))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(last),
        )
}

fn header_row() -> impl IntoElement {
    div()
        .id("keymap-header")
        .child(
            columns("Action", "Keybinding", "When", "Source", div())
                .h(size(theme::KEYMAP_HEADER_HEIGHT))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED)),
        )
        .test_support()
}

fn group_row(group: KeymapGroup) -> impl IntoElement {
    div()
        .id(format!("keymap-group-{}", group.id()))
        .h(size(theme::KEYMAP_GROUP_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(size(theme::SPACE_14))
        .bg(color(theme::BACKGROUND))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(group.heading())
        .test_support()
}

/// Key caps 4 apart, chord steps joined by "then".
fn key_caps(keys: &str, mac: bool, mono: &gpui_kit::SharedString) -> impl IntoElement {
    let steps = keymap::key_caps(keys, mac);
    let mut out = div().flex().items_center().gap(size(theme::SPACE_4));
    for (i, step) in steps.into_iter().enumerate() {
        if i > 0 {
            out = out.child(
                div()
                    .px(size(theme::SPACE_2))
                    .text_size(theme::text(theme::TEXT_XS))
                    .text_color(color(theme::MUTED))
                    .child("then"),
            );
        }
        for cap in step {
            out = out.child(
                div()
                    .min_w(size(theme::KEYMAP_KEY_SIZE))
                    .h(theme::room(theme::KEYMAP_KEY_SIZE, theme::TEXT_XS))
                    .px(size(theme::SPACE_6))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_CHIP))
                    .bg(color(theme::ELEVATED))
                    .border_1()
                    .border_b_2()
                    .border_color(color(theme::BORDER_STRONG))
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_XS))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(cap),
            );
        }
    }
    out
}

fn action_row(
    row: &Row,
    label: &'static str,
    recording: bool,
    mac: bool,
    mono: &gpui_kit::SharedString,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let action = row.action.clone();
    let keys: AnyElement = if recording {
        div()
            .id("keymap-recording")
            .h(theme::room(theme::KEYMAP_RECORDING_HEIGHT, theme::TEXT_SM))
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::PRIMARY))
            .bg(color(theme::SUNKEN))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .child(
                div()
                    .size(size(theme::KEYMAP_DOT))
                    .rounded_full()
                    .bg(color(theme::DANGER)),
            )
            .child("Press keys…")
            .child(div().text_color(color(theme::MUTED)).child("Esc to cancel"))
            .test_support()
            .into_any_element()
    } else if let Some(keys) = &row.keys {
        let start = action.clone();
        div()
            .flex()
            .items_center()
            .child(
                div()
                    .id(element_id("keymap-keys", &row.action))
                    .cursor_pointer()
                    .aria_label(keys.clone())
                    .child(key_caps(keys, mac, mono))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.start_recording(&start, cx)
                    }))
                    .test_support(),
            )
            .when_some(row.conflict.as_deref(), |this, other| {
                this.child(
                    div()
                        .id(element_id("keymap-conflict", &row.action))
                        .ml(size(theme::SPACE_10))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::WARNING))
                        .child(format!("▲ Also “{}”", label_of(other)))
                        .test_support(),
                )
            })
            .into_any_element()
    } else {
        let start = action.clone();
        chip()
            .id(element_id("keymap-add", &row.action))
            .text_color(color(theme::MUTED))
            .cursor_pointer()
            .child("+ Add")
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.start_recording(&start, cx)),
            )
            .test_support()
            .into_any_element()
    };
    let (source, source_color) = match (recording, row.source) {
        (true, _) => ("Recording", theme::MUTED),
        (false, Source::Default) => ("Default", theme::MUTED),
        (false, Source::User) => ("User", theme::PRIMARY),
        (false, Source::NotSet) => ("Not set", theme::SUBTLE),
    };
    let reset: AnyElement = if row.source == Source::User && !recording {
        chip()
            .id(element_id("keymap-reset", &row.action))
            .cursor_pointer()
            .child("Reset")
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.reset_keymap_binding(&action, cx)
            }))
            .test_support()
            .into_any_element()
    } else {
        div().into_any_element()
    };
    div()
        .id(element_id("keymap-row", &row.action))
        .flex_shrink_0()
        .child(
            columns(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(label),
                keys,
                div()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::MUTED))
                    .child(when_label(row.when.as_deref())),
                div()
                    .id(element_id("keymap-source", &row.action))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(source_color))
                    .aria_label(source)
                    .child(source)
                    .test_support(),
                reset,
            )
            .h(size(theme::KEYMAP_ROW_HEIGHT))
            .when(recording, |r| r.bg(color(theme::ELEVATED))),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use coris_project::FsEvent;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, WindowHandle, px};

    use super::*;
    use crate::files::tests::{Opened, open_proj};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::{palette, settings_view};

    /// Free on both platforms and in every context.
    const FREE: &str = "alt-shift-j";

    fn user_dir(proj: &Path) -> PathBuf {
        proj.parent().unwrap().join("user")
    }

    /// The folder, with `keymap` as the user's `keymap.json` when not empty.
    fn open_with(cx: &mut TestAppContext, keymap: &str) -> Opened {
        let keymap = keymap.to_owned();
        open_proj(cx, move |proj| {
            if !keymap.is_empty() {
                let user = user_dir(proj);
                std::fs::create_dir_all(&user).unwrap();
                std::fs::write(user.join("keymap.json"), keymap).unwrap();
            }
        })
    }

    fn file(o: &Opened) -> PathBuf {
        o.dir.path().join("user").join("keymap.json")
    }

    fn written(o: &Opened) -> Vec<KeymapEntry> {
        keymap::read_keymap(&file(o)).0
    }

    fn open_page(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-keymap");
        assert!(present(cx, o.window, "keymap-page"));
    }

    fn press(cx: &mut TestAppContext, window: WindowHandle<Root>, key: &str) {
        let key = key.to_owned();
        with(cx, window, move |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    fn row(action: &str) -> String {
        element_id("keymap-row", action)
    }

    fn height(cx: &mut TestAppContext, o: &Opened, id: &str) -> gpui_kit::Pixels {
        let id = id.to_owned();
        with(cx, o.window, move |w, _| w.find(id).bounds().size.height)
    }

    fn focus_search(cx: &mut TestAppContext, o: &Opened) {
        let search = cx.update(|cx| o.shell.read(cx).keymap.search.clone().unwrap());
        with(cx, o.window, move |w, cx| {
            let handle = search.read(cx).focus_handle(cx);
            w.focus(&handle, cx);
        });
    }

    fn type_search(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let search = cx.update(|cx| o.shell.read(cx).keymap.search.clone().unwrap());
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            search.update(cx, |s, cx| s.set_value(text, w, cx))
        });
        cx.run_until_parked();
    }

    fn palette_query(cx: &mut TestAppContext, o: &Opened) -> Option<String> {
        cx.update(|cx| {
            let palette = o.shell.read(cx).palette.clone()?;
            Some(palette.read(cx).query.read(cx).value().to_string())
        })
    }

    #[gpui_kit::test]
    fn every_catalogue_action_exists_and_is_bound_but_stop_turn_and_the_box_click(
        cx: &mut TestAppContext,
    ) {
        let _o = open_with(cx, "");
        cx.update(|cx| {
            for item in CATALOGUE {
                assert!(
                    cx.build_action(item.action, None).is_ok(),
                    "{}",
                    item.action
                );
            }
            for d in default_bindings(cx) {
                assert_eq!(
                    d.keys.is_none(),
                    matches!(
                        d.action.as_str(),
                        "agent::StopTurn"
                            | "palette::TogglePalette"
                            // `068`: those with no key of their own.
                            | "menu::NewFile"
                            | "menu::SaveAll"
                            | "menu::ToggleAutoSave"
                            | "menu::RevertFile"
                            | "menu::ToggleRenderWhitespace"
                            | "menu::ToggleBlockComment"
                            | "menu::DuplicateSelection"
                            | "menu::AddCursorsToLineEnds"
                            | "menu::GoToBracket"
                            | "menu::LastEditLocation"
                            // `078`.
                            | "menu::PeekReferences"
                            // `084`.
                            | "menu::GoToTypeDefinition"
                            | "menu::FindAllImplementations"
                            | "agent::AddFileToChat"
                            | "agent::AddSelectionToChat"
                            | "agent::ExplainSelection"
                            // `075`.
                            | "editor::Refactor"
                            | "menu::FormatSelection"
                            | "menu::SaveWithoutFormatting"
                            // `072`.
                            | "search::UndoFilesChange"
                            // `080`.
                            | "search::NewSearchEditor"
                            | "search::OpenResultsInEditor"
                            | "search::SendResultsToAgent"
                            | "editor::ToggleFileBlame"
                            // `077`.
                            | "menu::ShowTests"
                            | "tests::RunAllTests"
                            | "tests::RunFailedTests"
                            | "tests::RunLastTests"
                            // `082`.
                            | "tests::RunTestsAfterEachTurn"
                            | "tests::RunTestAtCursor"
                            | "tests::RunTestsInFile"
                            // `071`.
                            | "menu::RunSelectedText"
                            | "menu::RunActiveFile"
                            | "menu::ClearTerminal"
                            | "menu::KillTerminal"
                    ),
                    "{} has {:?}",
                    d.action,
                    d.keys
                );
            }
        });
    }

    #[gpui_kit::test]
    fn the_sidebar_keys_hide_and_show_each_sidebar(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        let (sessions, right) = if cfg!(target_os = "macos") {
            ("cmd-b", "cmd-alt-b")
        } else {
            ("ctrl-b", "ctrl-alt-b")
        };
        assert!(present(cx, o.window, "sessions"));
        press(cx, o.window, sessions);
        assert!(!present(cx, o.window, "sessions"));
        press(cx, o.window, sessions);
        assert!(present(cx, o.window, "sessions"));
        assert!(present(cx, o.window, "right-sidebar"));
        press(cx, o.window, right);
        assert!(!present(cx, o.window, "right-sidebar"));
        press(cx, o.window, right);
        assert!(present(cx, o.window, "right-sidebar"));
    }

    #[gpui_kit::test]
    fn go_to_file_opens_the_palette_on_files(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        press(cx, o.window, palette::FILES_KEY);
        assert!(present(cx, o.window, "quick-pick"));
    }

    #[gpui_kit::test]
    fn the_user_keymap_applies_from_the_start(cx: &mut TestAppContext) {
        let o = open_with(
            cx,
            &format!(
                r#"[ {{ "keys": "{FREE}", "action": "settings::OpenSettings" }},
                     {{ "keys": "ctrl-alt-x", "action": "nope::Nope" }} ]"#
            ),
        );
        // The replaced default no longer opens settings.
        press(cx, o.window, settings_view::SETTINGS_KEY);
        assert!(!present(cx, o.window, "settings-view"));
        press(cx, o.window, FREE);
        assert!(present(cx, o.window, "settings-view"));
        click(cx, o.window, "settings-nav-keymap");
        assert_eq!(
            label(cx, o.window, "keymap-skipped-2"),
            "Skipped entry 2: unknown action nope::Nope"
        );
        assert_eq!(
            label(
                cx,
                o.window,
                &element_id("keymap-source", "settings::OpenSettings")
            ),
            "User"
        );
    }

    #[gpui_kit::test]
    fn the_page_has_the_designed_parts(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        assert_eq!(
            height(cx, &o, "keymap-header"),
            px(theme::KEYMAP_HEADER_HEIGHT)
        );
        assert_eq!(
            height(cx, &o, "keymap-group-general"),
            px(theme::KEYMAP_GROUP_HEIGHT)
        );
        assert_eq!(
            height(cx, &o, &row("palette::GoToFile")),
            px(theme::KEYMAP_ROW_HEIGHT)
        );
        assert_eq!(
            height(cx, &o, &element_id("keymap-keys", "palette::GoToFile")),
            px(theme::KEYMAP_KEY_SIZE)
        );
        let search = with(cx, o.window, |w, _| w.find("keymap-search").bounds().size);
        assert_eq!(
            (search.width, search.height),
            (px(theme::KEYMAP_SEARCH_WIDTH), px(theme::CONTROL_HEIGHT))
        );
        let ys: Vec<_> = KeymapGroup::ALL
            .iter()
            .map(|g| {
                let id = format!("keymap-group-{}", g.id());
                with(cx, o.window, move |w, _| w.find(id).bounds().origin.y)
            })
            .collect();
        assert!(ys.windows(2).all(|w| w[0] < w[1]), "groups in order");
        assert_eq!(
            label(
                cx,
                o.window,
                &element_id("keymap-source", "agent::StopTurn")
            ),
            "Not set"
        );
        assert!(present(
            cx,
            o.window,
            &element_id("keymap-add", "agent::StopTurn")
        ));
        assert_eq!(label(cx, o.window, "keymap-filter-changed"), "Changed · 0");
        let n = CATALOGUE.len();
        let conflicts = BASE_CONFLICTS;
        assert_eq!(
            label(cx, o.window, "keymap-footer"),
            format!(
                "{n} actions · 0 changed from the base keymap · {conflicts} conflicts. A conflict is two \
                 actions on the same keys in overlapping contexts; the more specific “When” wins."
            )
        );
        if conflicts > 0 {
            // VS Code's Ctrl Shift V on Linux: the terminal's Paste wins there.
            for action in ["editor::ToggleMarkdownPreview", "terminal::Paste"] {
                assert!(present(
                    cx,
                    o.window,
                    &element_id("keymap-conflict", action)
                ));
            }
        }
    }

    /// Conflicts of the base keymap: on Linux Markdown preview and the
    /// terminal's Paste share Ctrl Shift V, as in VS Code (`018` FR-024).
    const BASE_CONFLICTS: usize = if cfg!(target_os = "macos") { 0 } else { 2 };

    #[gpui_kit::test]
    fn search_by_name_and_by_keys(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        type_search(cx, &o, "split");
        assert!(present(cx, o.window, &row("split::SplitRight")));
        assert!(!present(cx, o.window, &row("palette::TogglePalette")));
        assert!(present(cx, o.window, "keymap-group-git"), "groups stay");

        type_search(cx, &o, "");
        focus_search(cx, &o);
        press(cx, o.window, palette::FILES_KEY);
        assert!(
            !present(cx, o.window, "quick-pick"),
            "the keys search instead"
        );
        assert!(present(cx, o.window, &row("palette::GoToFile")));
        assert!(!present(cx, o.window, &row("split::SplitRight")));
        assert!(present(cx, o.window, "keymap-search-keys"));
    }

    #[gpui_kit::test]
    fn filters_keep_changed_and_conflicting_rows(cx: &mut TestAppContext) {
        let sidebar = if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        };
        let o = open_with(
            cx,
            &format!(r#"[ {{ "keys": "{sidebar}", "action": "palette::OpenCommands" }} ]"#),
        );
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "keymap-filter-changed"), "Changed · 1");
        assert_eq!(
            label(cx, o.window, "keymap-filter-conflicts"),
            format!("Conflicts · {}", 2 + BASE_CONFLICTS)
        );
        assert!(present(
            cx,
            o.window,
            &element_id("keymap-conflict", "palette::OpenCommands")
        ));
        click(cx, o.window, "keymap-filter-changed");
        assert!(present(cx, o.window, &row("palette::OpenCommands")));
        assert!(!present(cx, o.window, &row("shell::ToggleSessionsSidebar")));
        click(cx, o.window, "keymap-filter-conflicts");
        assert!(present(cx, o.window, &row("palette::OpenCommands")));
        assert!(present(cx, o.window, &row("shell::ToggleSessionsSidebar")));
        assert!(!present(cx, o.window, &row("palette::TogglePalette")));
        click(cx, o.window, "keymap-filter-all");
        assert!(present(cx, o.window, &row("palette::TogglePalette")));
        assert!(label(cx, o.window, "keymap-footer").contains(&format!(
            "1 changed from the base keymap · {} conflicts.",
            2 + BASE_CONFLICTS
        )));
    }

    #[gpui_kit::test]
    fn recording_saves_a_combination_after_the_chord_wait(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        let action = "palette::OpenCommands";
        click(cx, o.window, &element_id("keymap-keys", action));
        assert!(present(cx, o.window, "keymap-recording"));
        assert_eq!(
            label(cx, o.window, &element_id("keymap-source", action)),
            "Recording"
        );
        press(cx, o.window, FREE);
        assert!(written(&o).is_empty(), "waits for a second step");
        cx.executor().advance_clock(Duration::from_millis(1100));
        cx.run_until_parked();
        assert_eq!(
            written(&o),
            [KeymapEntry {
                keys: FREE.into(),
                action: action.into(),
                when: None
            }]
        );
        assert_eq!(
            label(cx, o.window, &element_id("keymap-source", action)),
            "User"
        );
        assert!(label(cx, o.window, "status-saved").ends_with("keymap.json"));

        // It works at once, and Reset brings the default back.
        press(cx, o.window, FREE);
        assert_eq!(palette_query(cx, &o).as_deref(), Some(">"));
        press(cx, o.window, "escape");
        click(cx, o.window, &element_id("keymap-reset", action));
        assert!(written(&o).is_empty());
        assert_eq!(std::fs::read_to_string(file(&o)).unwrap().trim(), "[]");
        assert_eq!(
            label(cx, o.window, &element_id("keymap-source", action)),
            "Default"
        );
    }

    #[gpui_kit::test]
    fn recording_takes_a_chord_and_escape_cancels(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        let action = "split::SplitRight";
        click(cx, o.window, &element_id("keymap-keys", action));
        press(cx, o.window, "escape");
        assert!(!present(cx, o.window, "keymap-recording"));
        assert!(!file(&o).exists(), "nothing changed");

        click(cx, o.window, &element_id("keymap-keys", action));
        // Recording takes the palette's keys instead of opening it.
        press(cx, o.window, palette::FILES_KEY);
        assert!(!present(cx, o.window, "quick-pick"));
        cx.executor().advance_clock(Duration::from_millis(300));
        press(cx, o.window, "s");
        assert_eq!(written(&o)[0].keys, format!("{} s", palette::FILES_KEY));
        assert!(!present(cx, o.window, "keymap-recording"));
    }

    #[gpui_kit::test]
    fn add_gives_stop_turn_keys(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        // The row is below the fold of the whole list.
        type_search(cx, &o, "stop turn");
        click(cx, o.window, &element_id("keymap-add", "agent::StopTurn"));
        press(cx, o.window, FREE);
        cx.executor().advance_clock(Duration::from_millis(1100));
        cx.run_until_parked();
        assert_eq!(
            label(
                cx,
                o.window,
                &element_id("keymap-source", "agent::StopTurn")
            ),
            "User"
        );
    }

    #[gpui_kit::test]
    fn a_user_binding_wins_over_an_equally_specific_default(cx: &mut TestAppContext) {
        let o = open_with(
            cx,
            &format!(
                r#"[ {{ "keys": "{}", "action": "palette::OpenCommands" }} ]"#,
                palette::FILES_KEY
            ),
        );
        press(cx, o.window, palette::FILES_KEY);
        assert_eq!(palette_query(cx, &o).as_deref(), Some(">"));
    }

    #[gpui_kit::test]
    fn a_hand_edit_of_the_file_applies(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        let dir = o.dir.path().join("user");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("keymap.json"),
            format!(r#"[ {{ "keys": "{FREE}", "action": "split::SplitRight" }} ]"#),
        )
        .unwrap();
        cx.update(|cx| {
            o.shell.update(cx, |shell, cx| {
                shell.reload_settings_in(&FsEvent::DirChanged(dir.clone()), cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(
            label(
                cx,
                o.window,
                &element_id("keymap-source", "split::SplitRight")
            ),
            "User"
        );
    }

    #[gpui_kit::test]
    fn open_keymap_json_opens_a_tab_on_the_file(cx: &mut TestAppContext) {
        let o = open_with(cx, "");
        open_page(cx, &o);
        click(cx, o.window, "keymap-open-file");
        cx.run_until_parked();
        let path = file(&o);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[]\n");
        let open = cx.update(|cx| {
            o.shell
                .read(cx)
                .editors
                .read(cx)
                .docs()
                .iter()
                .any(|d| d.path == path)
        });
        assert!(open);
    }
}
