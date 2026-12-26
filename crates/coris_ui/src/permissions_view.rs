//! Settings › Permissions (`015-settings-permissions`): the default mode,
//! the six actions, command rules and trusted folders, written at the scope
//! General's chips select. The merge of the layers and the decisions live in
//! `coris_agent::permissions`; this module draws them, writes the settings
//! and the trust, and hands each folder's policy to the agent sessions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use coris_agent::permissions::{
    Action, LayerSource, Level, Mode, PermissionLayer, PermissionValues, Policy, Rule, RuleKind,
    always_rules, may_loosen,
};
use coris_settings::{Scope, SettingsScope};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use serde_json::{Value, json};

use crate::Shell;
use crate::general_view::GeneralScope;
use crate::git_settings_view::caption;
use crate::settings_view::short_path;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};

const LOOSER: &str = "Only the user settings or a trusted folder can allow more";
const IGNORED: &str = "Ignored: only the user settings or a trusted folder can allow more";
const RULES_NOTE: &str = "Checked before “Run terminal commands”. The first matching rule wins, \
                          Deny before Allow. “Always allow” on a permission request adds a rule \
                          here.";

/// The page's state, kept by the shell.
#[derive(Default)]
pub struct PermissionsPage {
    pattern: Option<Entity<InputState>>,
}

pub(crate) fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Ask => "Ask",
        Mode::AcceptEdits => "Accept edits",
        Mode::Auto => "Auto",
    }
}

fn mode_hint(mode: Mode) -> &'static str {
    match mode {
        Mode::Ask => "Every edit and every command asks first.",
        Mode::AcceptEdits => "File edits in the workspace go through; commands still ask.",
        Mode::Auto => {
            "The agent decides. Deny rules and untrusted folders still apply. Messages to a session, archiving and splitting work still ask."
        }
    }
}

fn action_hint(action: Action) -> Option<&'static str> {
    match action {
        Action::RunCommand => Some("unless a rule matches"),
        Action::Network => Some("fetch, install, clone"),
        Action::SessionSplit => Some("shows every part first"),
        _ => None,
    }
}

fn level_label(level: Level) -> &'static str {
    match level {
        Level::Allow => "Allow",
        Level::Ask => "Ask",
        Level::Deny => "Deny",
    }
}

fn level_color(level: Level) -> u32 {
    match level {
        Level::Allow => theme::SUCCESS,
        Level::Ask => theme::FOREGROUND_BRIGHT,
        Level::Deny => theme::DANGER,
    }
}

/// What SAVED AS shows: the scope's file, then the mode and the actions as
/// they apply at the scope.
fn saved_as(file: &str, values: &PermissionValues) -> String {
    let mut text = format!(
        "// {file}\n\"permissions\": {{\n  \"mode\": \"{}\"",
        values.mode.key()
    );
    for action in Action::ALL {
        text.push_str(&format!(
            ",\n  \"{}\": \"{}\"",
            action.key(),
            values.level(action).key()
        ));
    }
    text.push_str("\n}");
    text
}

/// A rule as the list shows it.
struct Listed {
    rule: Rule,
    /// The layer it is written in.
    written: GeneralScope,
    /// Its index in that layer's `permissions.rules`.
    index: usize,
    label: String,
    ignored: bool,
}

/// One layer that applies at a scope.
struct ScopeLayer {
    scope: GeneralScope,
    source: LayerSource,
    layer: PermissionLayer,
    problems: Vec<String>,
}

impl Shell {
    pub(crate) fn init_permissions_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = cx.new(|cx| InputState::new(window, cx).placeholder("npm run *"));
        self.permissions_page.pattern = Some(pattern);
    }

    pub(crate) fn is_trusted_folder(&self, root: &Path) -> bool {
        self.state.is_trusted(root).unwrap_or(false)
    }

    fn layer_source(&self, scope: &GeneralScope) -> LayerSource {
        match scope {
            GeneralScope::User => LayerSource::User,
            GeneralScope::Workspace => LayerSource::Workspace,
            GeneralScope::Folder(root) => LayerSource::Folder {
                // What it lets agents do more counts once the user allowed
                // it (`091` US2.8).
                trusted: self.is_trusted_folder(root) && self.own_rules_count(root),
            },
        }
    }

    /// The layers that apply at `scope`, widest first.
    fn scope_layers(&self, scope: &GeneralScope) -> Vec<ScopeLayer> {
        let mut scopes = vec![GeneralScope::User];
        if *scope != GeneralScope::User {
            scopes.push(GeneralScope::Workspace);
        }
        if let GeneralScope::Folder(_) = scope {
            scopes.push(scope.clone());
        }
        scopes
            .into_iter()
            .map(|s| {
                let (layer, problems) = match self.settings.layer_value(s.scope(), "permissions") {
                    Some(value) => PermissionLayer::parse(value),
                    None => (PermissionLayer::default(), Vec::new()),
                };
                ScopeLayer {
                    source: self.layer_source(&s),
                    scope: s,
                    layer,
                    problems,
                }
            })
            .collect()
    }

    fn values_of(layers: &[ScopeLayer], folder: Option<&Path>) -> PermissionValues {
        let layers: Vec<(LayerSource, PermissionLayer)> =
            layers.iter().map(|l| (l.source, l.layer.clone())).collect();
        PermissionValues::combine(&layers, folder)
    }

    /// The mode a new session in `root` starts in (`048` US4).
    pub(crate) fn default_mode(&self, root: &Path) -> Mode {
        let layers = self.scope_layers(&GeneralScope::Folder(root.to_path_buf()));
        Self::values_of(&layers, Some(root)).mode
    }

    /// Each available folder's policy: its layers, every folder's trust as
    /// the roots, and its own trust for its sessions' commands (R2, R8).
    pub(crate) fn permission_policies(&self) -> BTreeMap<PathBuf, Policy> {
        let canonical = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let roots: Vec<(PathBuf, bool)> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| (canonical(&p.root), self.is_trusted_folder(&p.root)))
            .collect();
        self.workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| {
                let layers = self.scope_layers(&GeneralScope::Folder(p.root.clone()));
                let policy = Policy {
                    values: Self::values_of(&layers, Some(&p.root)),
                    roots: roots.clone(),
                    workdir: canonical(&p.root),
                    workdir_trusted: self.is_trusted_folder(&p.root),
                    // Each session has its own.
                    guarded: Vec::new(),
                };
                (p.root.clone(), policy)
            })
            .collect()
    }

    /// What holds in `folder` when it is added to a session of another one:
    /// its own settings, and the user's Deny rules pinned to it. Only what
    /// is stricter counts (`085` FR-017).
    pub(crate) fn added_layer(&self, folder: &Path) -> PermissionLayer {
        let open = self
            .workspace
            .projects
            .iter()
            .find(|p| p.root.canonicalize().is_ok_and(|root| root == folder));
        let value = match open {
            Some(p) => self
                .settings
                .layer_value(Scope::Project(&p.root), "permissions")
                .cloned(),
            None => {
                let mut store = coris_settings::SettingsStore::new(PathBuf::new());
                store.add_project(folder);
                store
                    .layer_value(Scope::Project(folder), "permissions")
                    .cloned()
            }
        };
        let mut layer =
            value.map_or_else(PermissionLayer::default, |v| PermissionLayer::parse(&v).0);
        let pinned = |r: &Rule| {
            r.kind == RuleKind::Deny
                && r.folder
                    .as_ref()
                    .and_then(|f| f.canonicalize().ok())
                    .is_some_and(|f| f == folder)
        };
        let user = self.raw_rules(Scope::User).into_iter();
        let user = user.filter_map(|r| serde_json::from_value::<Rule>(r).ok());
        layer.rules.extend(user.filter(pinned));
        layer
    }

    /// Sends every session the policy of its folder, after a settings or
    /// trust change (US4.7).
    pub(crate) fn refresh_policies(&mut self, cx: &mut Context<Self>) {
        self.refresh_own_rules();
        self.look_at_folders(cx);
        let policies = self.permission_policies();
        let answers = self.answers_now();
        self.refresh_added_folders(&[], cx);
        self.agents.update(cx, |agents, cx| {
            agents.set_answers(answers);
            agents.set_policies(policies, cx)
        });
        self.pages_read_again(cx);
        self.refresh_mcp(cx);
        self.refresh_lsp(cx);
    }

    /// Saves a folder's trust in the user's data, never in the folder
    /// (FR-009), and tells the git panel and the sessions.
    pub(crate) fn set_folder_trust(
        &mut self,
        root: PathBuf,
        trusted: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(e) = self.state.set_trusted(&root, trusted) {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save the trusted folder: {e}")),
                window,
                cx,
            );
            return;
        }
        self.sync_git(window, cx);
        self.refresh_policies(cx);
        cx.notify();
    }

    /// The raw rules of the layer at `scope`.
    fn raw_rules(&self, scope: Scope<'_>) -> Vec<Value> {
        match self.settings.layer_value(scope, "permissions.rules") {
            Some(Value::Array(rules)) => rules.clone(),
            _ => Vec::new(),
        }
    }

    fn write_rules(&mut self, rules: Vec<Value>, window: &mut Window, cx: &mut Context<Self>) {
        self.write_general("permissions.rules", Value::Array(rules), window, cx);
    }

    /// "+ Allow" / "+ Deny": a rule for the selected scope; an empty or
    /// repeated pattern adds nothing.
    fn add_rule(&mut self, kind: RuleKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.permissions_page.pattern.clone() else {
            return;
        };
        let pattern = field.read(cx).value().trim().to_owned();
        if pattern.is_empty() {
            return;
        }
        let scope = self.general.scope.clone();
        if kind == RuleKind::Allow && !may_loosen(self.layer_source(&scope)) {
            return;
        }
        let mut rules = self.raw_rules(scope.scope());
        let rule = json!({ "kind": kind_key(kind), "pattern": pattern });
        let exists = rules.iter().any(|r| {
            serde_json::from_value::<Rule>(r.clone())
                .is_ok_and(|r| r.kind == kind && r.pattern.trim() == pattern && r.folder.is_none())
        });
        if !exists {
            rules.push(rule);
            self.write_rules(rules, window, cx);
        }
        field.update(cx, |f, cx| f.set_value("", window, cx));
    }

    /// "Allow always" on a command: Allow rules for its prefixes in the
    /// user's own settings, pinned to the session's folder (R9), so a click
    /// never writes inside the repository.
    pub(crate) fn add_always_rules(
        &mut self,
        folder: &Path,
        command: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut rules = self.raw_rules(Scope::User);
        let mut added = false;
        for pattern in always_rules(command) {
            let exists = rules.iter().any(|r| {
                serde_json::from_value::<Rule>(r.clone()).is_ok_and(|r| {
                    r.kind == RuleKind::Allow
                        && r.pattern == pattern
                        && r.folder.as_deref() == Some(folder)
                })
            });
            if !exists {
                rules.push(json!({ "kind": "allow", "pattern": pattern, "folder": folder }));
                added = true;
            }
        }
        if !added {
            return;
        }
        let result = self
            .settings
            .write(Scope::User, "permissions.rules", Value::Array(rules));
        if let Err(error) = result {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save the rule: {error}")),
                window,
                cx,
            );
        }
        self.apply_settings_change(cx);
    }

    fn remove_rule(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut rules = self.raw_rules(self.general.scope.scope());
        if index < rules.len() {
            rules.remove(index);
            self.write_rules(rules, window, cx);
        }
    }

    /// The rules that apply at the selected scope, with where each is
    /// written. At User every user rule is listed, pinned or not.
    fn listed_rules(&self, layers: &[ScopeLayer]) -> Vec<Listed> {
        let selected = &self.general.scope;
        let folder = match selected {
            GeneralScope::Folder(root) => Some(root.as_path()),
            _ => None,
        };
        let mut listed = Vec::new();
        for layer in layers {
            for (index, value) in self.raw_rules(layer.scope.scope()).iter().enumerate() {
                let Ok(rule) = serde_json::from_value::<Rule>(value.clone()) else {
                    continue;
                };
                if rule.pattern.trim().is_empty() {
                    continue;
                }
                let label = match (&layer.scope, &rule.folder) {
                    (GeneralScope::User, Some(pinned)) => {
                        if *selected != GeneralScope::User && folder != Some(pinned.as_path()) {
                            continue;
                        }
                        self.folder_name(pinned)
                    }
                    (GeneralScope::User, None) => "User".to_owned(),
                    (GeneralScope::Workspace, _) => "Workspace".to_owned(),
                    (GeneralScope::Folder(root), _) => self.folder_name(root),
                };
                listed.push(Listed {
                    ignored: rule.kind == RuleKind::Allow && !may_loosen(layer.source),
                    rule,
                    written: layer.scope.clone(),
                    index,
                    label,
                });
            }
        }
        listed
    }

    /// The status bar's "Saved to …" while Permissions is active.
    pub(crate) fn permissions_saved_to(&self) -> Option<String> {
        self.settings
            .file(self.general.scope.scope())
            .map(short_path)
    }

    pub(crate) fn permissions_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let scope = self.general.scope.clone();
        let layers = self.scope_layers(&scope);
        let folder = match &scope {
            GeneralScope::Folder(root) => Some(root.clone()),
            _ => None,
        };
        let values = Self::values_of(&layers, folder.as_deref());
        // What the scope inherits, for the options it may not loosen.
        let inherited = (!may_loosen(self.layer_source(&scope)))
            .then(|| Self::values_of(&layers[..layers.len() - 1], folder.as_deref()));
        let problems: Vec<String> = layers.iter().flat_map(|l| l.problems.clone()).collect();
        let error = self.settings.file(scope.scope()).and_then(|file| {
            self.settings
                .errors()
                .into_iter()
                .find(|e| e.path == file)
                .map(|e| format!("{}:{}: {}", short_path(&e.path), e.line, e.message))
        });

        let mode = self.mode_row(values.mode, inherited.as_ref().map(|v| v.mode), cx);
        let mut actions = card();
        let mut sessions = card();
        let (between, own): (Vec<_>, Vec<_>) =
            Action::ALL.into_iter().partition(|a| a.between_sessions());
        for (i, action) in own.into_iter().enumerate() {
            actions = actions.child(self.action_row(
                action,
                values.level(action),
                inherited.as_ref().map(|v| v.level(action)),
                i == 0,
                cx,
            ));
        }
        for (i, action) in between.into_iter().enumerate() {
            sessions = sessions.child(self.action_row(
                action,
                values.level(action),
                inherited.as_ref().map(|v| v.level(action)),
                i == 0,
                cx,
            ));
        }
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(mode)
            .child(section(
                "ACTIONS",
                actions.id("perm-actions").test_support(),
            ))
            .child(section(
                "OTHER SESSIONS",
                sessions.id("perm-sessions").test_support(),
            ))
            .child(section("TRUSTED FOLDERS", self.trust_card(cx)));

        let file = match &scope {
            GeneralScope::Folder(root) => {
                format!("{}/.coris/settings.json", self.folder_name(root))
            }
            _ => self
                .settings
                .file(scope.scope())
                .map(short_path)
                .unwrap_or_else(|| "unsaved workspace".to_owned()),
        };
        let saved = saved_as(&file, &values);
        let right = div()
            .w(size(theme::PERM_RIGHT_COLUMN_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(size(theme::GENERAL_CAPTION_GAP))
                    .child(caption("COMMAND RULES"))
                    .child(self.rules_card(&layers, inherited.is_some(), cx))
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(RULES_NOTE),
                    ),
            )
            .child(section(
                "SAVED AS",
                div()
                    .id("perm-saved-as")
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .bg(color(theme::SUNKEN))
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .line_height(theme::code_line(theme::GIT_URL_LINE_HEIGHT, theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .overflow_hidden()
                    .aria_label(saved.clone())
                    .children(saved.lines().map(|line| {
                        div()
                            .whitespace_nowrap()
                            .child(SharedString::from(line.to_owned()))
                    }))
                    .test_support(),
            ));

        div()
            .id("perm-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .child(self.scope_row(cx))
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(
                                "A folder's setting overrides the workspace, which overrides the \
                                 user.",
                            ),
                    ),
            )
            .child(crate::settings_view::section_head(
                "Permissions",
                "What agents may do without asking. Anything set to Ask shows a permission \
                 request in the session; Deny is refused without asking.",
            ))
            .children(error.into_iter().chain(problems).map(|text| {
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(text)
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::GENERAL_COLUMN_GAP))
                    .child(left)
                    .child(right),
            )
            .test_support()
            .into_any_element()
    }

    /// The dot, "From …" and Reset of a key at the selected scope, as
    /// General draws them.
    fn marks(&self, key: &'static str) -> (bool, Option<&'static str>, Option<&'static str>) {
        let scope = &self.general.scope;
        if *scope == GeneralScope::User {
            return (false, None, None);
        }
        let origin = self.settings.origin(scope.scope(), key);
        let here = origin == Some(scope.layer());
        let from = (!here).then_some(match origin {
            Some(SettingsScope::Workspace) => "From Workspace",
            _ => "From User",
        });
        (here, from, here.then_some(key))
    }

    fn mode_row(&self, mode: Mode, inherited: Option<Mode>, cx: &mut Context<Self>) -> AnyElement {
        let key = "permissions.mode";
        let (here, from, reset) = self.marks(key);
        let options: Vec<Segment> = Mode::ALL
            .into_iter()
            .map(|m| Segment {
                id: format!("perm-mode-{}", m.key()),
                text: mode_label(m),
                active: m == mode,
                text_color: theme::FOREGROUND_BRIGHT,
                disabled: inherited.is_some_and(|i| m.looser_than(i)),
                value: Value::String(m.key().to_owned()),
            })
            .collect();
        div()
            .id("perm-mode")
            .relative()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .children(here.then(|| dot("perm-dot-mode", -theme::SPACE_10, theme::SPACE_6)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(size(theme::SPACE_6))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Default mode for new sessions")
                            .children(from.map(|t| from_label("perm-from-mode", t))),
                    )
                    .child(
                        div()
                            .id("perm-mode-hint")
                            .mt(size(theme::SPACE_2))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .aria_label(mode_hint(mode))
                            .child(mode_hint(mode))
                            .test_support(),
                    ),
            )
            .children(reset.map(|key| self.reset_chip("perm-reset-mode", key, cx)))
            .child(self.permission_segments(key, options, cx))
            .test_support()
            .into_any_element()
    }

    fn action_row(
        &self,
        action: Action,
        level: Level,
        inherited: Option<Level>,
        first: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let key = action_key(action);
        let (here, from, reset) = self.marks(key);
        let options: Vec<Segment> = Level::ALL
            .into_iter()
            .filter(|l| *l != Level::Allow || !action.never_allow())
            .map(|l| Segment {
                id: format!("perm-action-{}-{}", action.key(), l.key()),
                text: level_label(l),
                active: l == level,
                text_color: level_color(l),
                disabled: inherited.is_some_and(|i| l.looser_than(i)),
                value: Value::String(l.key().to_owned()),
            })
            .collect();
        div()
            .id(SharedString::from(format!("perm-action-{}", action.key())))
            .relative()
            .h(size(theme::PERM_ACTION_ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .pl(size(theme::SPACE_14))
            .pr(size(theme::SPACE_12))
            .when(!first, |r| {
                r.border_t_1().border_color(color(theme::BORDER))
            })
            .children(here.then(|| {
                dot(
                    format!("perm-dot-{}", action.key()),
                    theme::GENERAL_DOT_LEFT,
                    (theme::PERM_ACTION_ROW_HEIGHT - theme::GENERAL_DOT) / 2.,
                )
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap(size(theme::SPACE_6))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(action.label()),
                    )
                    .children(action_hint(action).map(|hint| {
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(hint)
                    }))
                    .children(from.map(|t| from_label(format!("perm-from-{}", action.key()), t))),
            )
            .children(
                reset.map(|key| self.reset_chip(format!("perm-reset-{}", action.key()), key, cx)),
            )
            .child(self.permission_segments(key, options, cx))
            .aria_label(action.label())
            .test_support()
            .into_any_element()
    }

    fn reset_chip(
        &self,
        id: impl Into<SharedString>,
        key: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        chip()
            .id(id.into())
            .flex_shrink_0()
            .cursor_pointer()
            .child("Reset")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.reset_general(key, window, cx)
            }))
            .test_support()
            .into_any_element()
    }

    fn permission_segments(
        &self,
        key: &'static str,
        options: Vec<Segment>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_shrink_0()
            .rounded(size(theme::RADIUS_BUTTON))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .overflow_hidden()
            .children(options.into_iter().enumerate().map(|(i, option)| {
                let Segment {
                    id,
                    text,
                    active,
                    text_color,
                    disabled,
                    value,
                } = option;
                div()
                    .id(SharedString::from(id))
                    .h(theme::room(theme::GENERAL_SEGMENT_HEIGHT, theme::TEXT_SM))
                    .px(size(theme::SPACE_10))
                    .flex()
                    .items_center()
                    .text_size(theme::text(theme::TEXT_SM))
                    .whitespace_nowrap()
                    .when(i > 0, |s| {
                        s.border_l_1().border_color(color(theme::BORDER_STRONG))
                    })
                    .when(active, |s| {
                        s.bg(color(theme::SELECTED)).text_color(color(text_color))
                    })
                    .when(!active && !disabled, |s| s.text_color(color(theme::MUTED)))
                    .when(!active && disabled, |s| {
                        s.text_color(color(theme::SUBTLE))
                            .aria_description("disabled")
                            .tooltip(|window, cx| Tooltip::new(LOOSER).build(window, cx))
                    })
                    .aria_label(text)
                    .aria_selected(active)
                    .child(text)
                    .when(!active && !disabled, |s| {
                        s.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.write_general(key, value.clone(), window, cx)
                            },
                        ))
                    })
                    .test_support()
            }))
            .into_any_element()
    }

    fn rules_card(
        &self,
        layers: &[ScopeLayer],
        no_allow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.general.scope.clone();
        let mut card = card().id("perm-rules");
        for (n, listed) in self.listed_rules(layers).into_iter().enumerate() {
            let removable = listed.written == selected;
            let (kind_text, kind_color) = match listed.rule.kind {
                RuleKind::Deny => ("Deny", theme::DANGER),
                RuleKind::Allow => ("Allow", theme::SUCCESS),
            };
            let index = listed.index;
            let set_in = format!("Set in {}", scope_name(&listed.written, self));
            card = card.child(
                div()
                    .id(SharedString::from(format!("perm-rule-{n}")))
                    .h(size(theme::PERM_RULE_ROW_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .pl(size(theme::SPACE_12))
                    .pr(size(theme::SPACE_10))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .id(SharedString::from(format!("perm-rule-{n}-kind")))
                            .w(size(theme::PERM_RULE_KIND_WIDTH))
                            .flex_shrink_0()
                            .text_size(theme::text(theme::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(if listed.ignored {
                                theme::SUBTLE
                            } else {
                                kind_color
                            }))
                            .child(kind_text)
                            .when(listed.ignored, |k| {
                                k.aria_description("ignored")
                                    .tooltip(|window, cx| Tooltip::new(IGNORED).build(window, cx))
                            })
                            .test_support(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(Fonts::mono(cx))
                            .text_size(theme::code(theme::TEXT_BASE))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(listed.rule.pattern.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(listed.label.clone()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("perm-rule-{n}-remove")))
                            .w(size(theme::PERM_REMOVE_WIDTH))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .text_size(theme::text(theme::PERM_REMOVE_SIZE))
                            .text_color(color(if removable {
                                theme::MUTED
                            } else {
                                theme::SUBTLE
                            }))
                            .child("×")
                            .when(removable, |b| {
                                b.cursor_pointer()
                                    .aria_label("Remove rule")
                                    .tooltip(|window, cx| {
                                        Tooltip::new("Remove rule").build(window, cx)
                                    })
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.remove_rule(index, window, cx)
                                        },
                                    ))
                            })
                            .when(!removable, |b| {
                                let tip = set_in.clone();
                                b.aria_label(set_in.clone())
                                    .aria_description("disabled")
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(tip.clone()).build(window, cx)
                                    })
                            })
                            .test_support(),
                    )
                    .aria_label(format!("{kind_text} {}", listed.rule.pattern))
                    .test_support(),
            );
        }
        let add = |id: &'static str, text: &'static str, kind: RuleKind, enabled: bool| {
            chip()
                .id(id)
                .flex_shrink_0()
                .child(text)
                .when(!enabled, |c| {
                    c.text_color(color(theme::SUBTLE))
                        .aria_description("disabled")
                        .tooltip(|window, cx| Tooltip::new(LOOSER).build(window, cx))
                })
                .when(enabled, |c| {
                    c.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| this.add_rule(kind, window, cx),
                    ))
                })
                .test_support()
        };
        let add_allow = add("perm-rule-add-allow", "+ Allow", RuleKind::Allow, !no_allow);
        let add_deny = add("perm-rule-add-deny", "+ Deny", RuleKind::Deny, true);
        card.child(
            div()
                .h(size(theme::PERM_ADD_ROW_HEIGHT))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .px(size(theme::SPACE_12))
                .child(
                    div()
                        .id("perm-rule-pattern")
                        .flex_1()
                        .min_w_0()
                        .h(theme::room(theme::PERM_PATTERN_HEIGHT, theme::TEXT_BASE))
                        .flex()
                        .items_center()
                        .px(size(theme::SPACE_8))
                        .rounded(size(theme::PERM_PATTERN_RADIUS))
                        .bg(color(theme::SUNKEN))
                        .border_1()
                        .border_color(color(theme::BORDER))
                        .font_family(Fonts::mono(cx))
                        .children(
                            self.permissions_page
                                .pattern
                                .as_ref()
                                .map(|state| Input::new(state).appearance(false).px_0()),
                        )
                        .test_support(),
                )
                .child(add_allow)
                .child(add_deny),
        )
        .test_support()
        .into_any_element()
    }

    fn trust_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut card = card().id("perm-trust");
        let projects: Vec<(String, PathBuf)> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| (p.name.clone(), p.root.clone()))
            .collect();
        let count = projects.len();
        for (n, (name, root)) in projects.into_iter().enumerate() {
            let trusted = self.is_trusted_folder(&root);
            let (state, description) = if trusted {
                ("Trusted", "Its code may run")
            } else {
                ("Restricted", "Nothing from it runs")
            };
            let contents = self.contents_line(&root).map(|line| {
                let root = root.clone();
                let open = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_folder_contents(&root, cx)
                });
                let id = SharedString::from(format!("perm-trust-{n}-contents"));
                crate::chat::link(id.into(), line.clone())
                    .role(gpui_kit::Role::Link)
                    .aria_label(format!("What {name} brings for agents: {line}"))
                    .min_w_0()
                    .truncate()
                    .on_click(open)
                    .test_support()
            });
            card = card.child(
                div()
                    .id(SharedString::from(format!("perm-trust-{n}")))
                    .h(size(theme::PERM_TRUST_ROW_HEIGHT))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .px(size(theme::SPACE_14))
                    .when(n + 1 < count, |r| {
                        r.border_b_1().border_color(color(theme::BORDER))
                    })
                    .child(
                        div()
                            .w(size(theme::PERM_TRUST_NAME_WIDTH))
                            .flex_shrink_0()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("perm-trust-{n}-description")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .gap(size(theme::SPACE_4))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .aria_label(description)
                            .child(description)
                            .children(contents.map(|c| {
                                div()
                                    .flex()
                                    .min_w_0()
                                    .gap(size(theme::SPACE_4))
                                    .child("\u{b7}")
                                    .child(c)
                            }))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("perm-trust-{n}-state")))
                            .w(size(theme::PERM_TRUST_STATE_WIDTH))
                            .flex_shrink_0()
                            .flex()
                            .justify_end()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .aria_label(state)
                            .child(state)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("perm-trust-{n}-switch")))
                            .w(size(theme::GENERAL_SWITCH_WIDTH))
                            .h(size(theme::GENERAL_SWITCH_HEIGHT))
                            .flex_shrink_0()
                            .rounded(size(theme::GENERAL_SWITCH_HEIGHT / 2.))
                            .px(size(theme::SPACE_2))
                            .flex()
                            .items_center()
                            .bg(color(if trusted {
                                theme::SUCCESS
                            } else {
                                theme::BORDER_STRONG
                            }))
                            .when(trusted, |s| s.justify_end())
                            .child(
                                div()
                                    .size(size(theme::GENERAL_SWITCH_KNOB))
                                    .rounded_full()
                                    .bg(color(theme::FOREGROUND_BRIGHT)),
                            )
                            .aria_label(format!("Trust {name}"))
                            .aria_selected(trusted)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.set_folder_trust(root.clone(), !trusted, window, cx)
                            }))
                            .test_support(),
                    )
                    .test_support(),
            );
        }
        card.test_support().into_any_element()
    }
}

struct Segment {
    id: String,
    text: &'static str,
    active: bool,
    text_color: u32,
    disabled: bool,
    value: Value,
}

fn kind_key(kind: RuleKind) -> &'static str {
    match kind {
        RuleKind::Allow => "allow",
        RuleKind::Deny => "deny",
    }
}

/// `permissions.<action>`, as a static key for the row marks.
fn action_key(action: Action) -> &'static str {
    match action {
        Action::Read => "permissions.read",
        Action::Edit => "permissions.edit",
        Action::RunCommand => "permissions.run_command",
        Action::Network => "permissions.network",
        Action::OutsideWorkspace => "permissions.outside_workspace",
        Action::GitPush => "permissions.git_push",
        Action::SessionRead => "permissions.session_read",
        Action::SessionMessage => "permissions.session_message",
        Action::SessionRename => "permissions.session_rename",
        Action::SessionArchive => "permissions.session_archive",
        Action::SessionSplit => "permissions.session_split",
    }
}

fn scope_name(scope: &GeneralScope, shell: &Shell) -> String {
    match scope {
        GeneralScope::User => "User".to_owned(),
        GeneralScope::Workspace => "Workspace".to_owned(),
        GeneralScope::Folder(root) => shell.folder_name(root),
    }
}

fn card() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .overflow_hidden()
}

fn section(title: &'static str, body: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(size(theme::GENERAL_CAPTION_GAP))
        .child(caption(title))
        .child(body)
}

fn dot(id: impl Into<SharedString>, left: f32, top: f32) -> impl IntoElement {
    div()
        .id(id.into())
        .absolute()
        .left(size(left))
        .top(size(top))
        .size(size(theme::GENERAL_DOT))
        .rounded_full()
        .bg(color(theme::PRIMARY))
        .test_support()
}

fn from_label(id: impl Into<SharedString>, text: &'static str) -> impl IntoElement {
    div()
        .id(id.into())
        .text_size(theme::text(theme::GENERAL_FROM_SIZE))
        .text_color(color(theme::SUBTLE))
        .aria_label(text)
        .child(text)
        .test_support()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use coris_agent::permissions::Level;
    use gpui_kit::TestAppContext;
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;
    use serde_json::json;

    use super::*;
    use crate::files::tests::Opened;
    use crate::general_view::tests::open_two;
    use crate::git_panel::tests::{click, label, present, with};

    fn open_page(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-permissions");
        assert!(present(cx, o.window, "perm-page"));
    }

    /// The folders stand under the actions, out of view at first.
    fn click_trust(cx: &mut TestAppContext, o: &Opened) {
        let down = gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-2000.)));
        with(cx, o.window, |w, cx| w.scroll("perm-page", down, cx));
        click(cx, o.window, "perm-trust-0-switch");
    }

    fn user_file(o: &Opened) -> PathBuf {
        o.dir.path().join("user").join("settings.json")
    }

    fn workspace_file(o: &Opened) -> PathBuf {
        o.dir.path().join("w.coris-workspace")
    }

    fn proj(o: &Opened) -> PathBuf {
        std::fs::canonicalize(o.dir.path().join("proj")).unwrap()
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn type_pattern(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let shell = o.shell.clone();
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            let field = shell.read(cx).permissions_page.pattern.clone().unwrap();
            field.update(cx, |f, cx| f.set_value(text, w, cx));
        });
    }

    fn rules(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        (0..)
            .map(|n| format!("perm-rule-{n}"))
            .take_while(|id| present(cx, o.window, id))
            .collect::<Vec<_>>()
            .iter()
            .map(|id| label(cx, o.window, id))
            .collect()
    }

    fn policy_of(cx: &mut TestAppContext, o: &Opened) -> Policy {
        let root = proj(o);
        cx.update(|cx| {
            o.shell
                .read(cx)
                .permission_policies()
                .into_iter()
                .find(|(r, _)| r.canonicalize().unwrap() == root)
                .map(|(_, p)| p)
                .unwrap()
        })
    }

    #[gpui_kit::test]
    fn the_mode_and_actions_write_the_user_file_and_the_preview(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        for id in ["perm-mode", "perm-actions", "perm-rules", "perm-trust"] {
            assert!(present(cx, o.window, id), "{id}");
        }
        let height = with(cx, o.window, |w, _| {
            w.find("perm-action-read").bounds().size.height
        });
        assert_eq!(height, px(theme::PERM_ACTION_ROW_HEIGHT));
        assert_eq!(
            label(cx, o.window, "perm-mode-hint"),
            "Every edit and every command asks first."
        );
        let saved = label(cx, o.window, "perm-saved-as");
        assert!(saved.contains("\"mode\": \"ask\""), "{saved}");
        assert!(saved.contains("\"read\": \"allow\""), "{saved}");
        assert!(saved.contains("\"outside_workspace\": \"deny\""), "{saved}");

        click(cx, o.window, "perm-mode-auto");
        assert_eq!(
            label(cx, o.window, "perm-mode-hint"),
            "The agent decides. Deny rules and untrusted folders still apply. Messages to a session, archiving and splitting work still ask."
        );
        assert!(read(&user_file(&o)).contains("\"mode\": \"auto\""));

        click(cx, o.window, "perm-action-git_push-deny");
        assert!(read(&user_file(&o)).contains("\"git_push\": \"deny\""));
        assert!(label(cx, o.window, "perm-saved-as").contains("\"git_push\": \"deny\""));
        assert_eq!(
            label(cx, o.window, "status-saved"),
            format!("Saved to {}", short_path(&user_file(&o)))
        );
        // The sessions' policy follows at once.
        let policy = policy_of(cx, &o);
        assert_eq!(policy.values.mode, Mode::Auto);
        assert_eq!(policy.values.level(Action::GitPush), Level::Deny);
    }

    /// `089` FR-007, `090` FR-003: the five actions between sessions stand
    /// apart, and the three that always ask have no Allow.
    #[gpui_kit::test]
    fn messages_and_archiving_cannot_be_allowed(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert!(present(cx, o.window, "perm-sessions"));
        for key in ["session_read", "session_rename"] {
            assert!(present(cx, o.window, &format!("perm-action-{key}-allow")));
        }
        for key in ["session_message", "session_archive", "session_split"] {
            assert!(!present(cx, o.window, &format!("perm-action-{key}-allow")));
            assert!(present(cx, o.window, &format!("perm-action-{key}-ask")));
        }
        click(cx, o.window, "perm-action-session_message-deny");
        assert!(read(&user_file(&o)).contains("\"session_message\": \"deny\""));
        let policy = policy_of(cx, &o);
        assert_eq!(policy.values.level(Action::SessionMessage), Level::Deny);
        click(cx, o.window, "perm-action-session_split-deny");
        assert_eq!(
            policy_of(cx, &o).values.level(Action::SessionSplit),
            Level::Deny
        );
    }

    #[gpui_kit::test]
    fn the_workspace_may_only_tighten_and_reset_removes_its_value(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        click(cx, o.window, "general-scope-workspace");
        assert_eq!(label(cx, o.window, "perm-from-edit"), "From User");
        // Looser than the user's Ask: disabled.
        click(cx, o.window, "perm-action-edit-allow");
        click(cx, o.window, "perm-mode-auto");
        assert!(!read(&workspace_file(&o)).contains("permissions"));

        click(cx, o.window, "perm-action-edit-deny");
        assert!(read(&workspace_file(&o)).contains("\"edit\": \"deny\""));
        assert!(present(cx, o.window, "perm-dot-edit"));
        click(cx, o.window, "perm-reset-edit");
        assert!(!read(&workspace_file(&o)).contains("\"edit\""));
        assert!(!present(cx, o.window, "perm-dot-edit"));
    }

    #[gpui_kit::test]
    fn rules_are_added_once_and_removed_where_they_are_written(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        type_pattern(cx, &o, "rm -rf *");
        click(cx, o.window, "perm-rule-add-deny");
        type_pattern(cx, &o, "rm -rf *");
        click(cx, o.window, "perm-rule-add-deny");
        type_pattern(cx, &o, "  ");
        click(cx, o.window, "perm-rule-add-allow");
        type_pattern(cx, &o, "cargo test *");
        click(cx, o.window, "perm-rule-add-allow");
        assert_eq!(rules(cx, &o), ["Deny rm -rf *", "Allow cargo test *"]);
        assert!(read(&user_file(&o)).contains("\"pattern\": \"cargo test *\""));
        assert_eq!(policy_of(cx, &o).values.deny, ["rm -rf *"]);

        click(cx, o.window, "perm-rule-0-remove");
        assert_eq!(rules(cx, &o), ["Allow cargo test *"]);
        assert!(!read(&user_file(&o)).contains("rm -rf"));

        // The workspace adds Deny rules only; the user's rule is listed but
        // removed only at User.
        click(cx, o.window, "general-scope-workspace");
        type_pattern(cx, &o, "make *");
        click(cx, o.window, "perm-rule-add-allow");
        assert!(!read(&workspace_file(&o)).contains("make"));
        click(cx, o.window, "perm-rule-add-deny");
        assert!(read(&workspace_file(&o)).contains("make *"));
        assert_eq!(rules(cx, &o), ["Allow cargo test *", "Deny make *"]);
        assert_eq!(label(cx, o.window, "perm-rule-0-remove"), "Set in User");
        click(cx, o.window, "perm-rule-0-remove");
        assert!(read(&user_file(&o)).contains("cargo test"));
    }

    #[gpui_kit::test]
    fn an_allow_rule_in_an_untrusted_folder_is_ignored(cx: &mut TestAppContext) {
        let o = open_two(
            cx,
            "",
            json!({}),
            r#"{ "permissions": { "mode": "auto",
                 "rules": [{ "kind": "allow", "pattern": "curl *" }] } }"#,
        );
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-0");
        assert_eq!(rules(cx, &o), ["Allow curl *"]);
        with(cx, o.window, |w, _| {
            assert_eq!(w.find("perm-rule-0-kind").description(), Some("ignored"))
        });
        assert_eq!(
            label(cx, o.window, "perm-mode-hint"),
            "Every edit and every command asks first."
        );
        let policy = policy_of(cx, &o);
        assert!(policy.values.allow.is_empty());
        assert_eq!(policy.values.mode, Mode::Ask);

        // Trusted, the folder's own layer may loosen, once the user allowed
        // that too (`091` US2.8).
        click_trust(cx, &o);
        assert_eq!(policy_of(cx, &o).values.mode, Mode::Ask);
        let root = proj(&o);
        let own = coris_project::brings::read_own(&root);
        let answers = crate::folder_contents::answers_to(own.runs(), true);
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.state.answer_contents(&root, &answers).unwrap();
                s.refresh_policies(cx);
            })
        });
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "perm-mode-hint"),
            "The agent decides. Deny rules and untrusted folders still apply. Messages to a session, archiving and splitting work still ask."
        );
        assert_eq!(policy_of(cx, &o).values.allow, ["curl *"]);
    }

    #[gpui_kit::test]
    fn a_trust_switch_saves_outside_the_folder(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "perm-trust-0-state"), "Restricted");
        assert_eq!(
            label(cx, o.window, "perm-trust-0-description"),
            "Nothing from it runs"
        );
        assert!(!policy_of(cx, &o).workdir_trusted);
        let before: Vec<_> = std::fs::read_dir(proj(&o)).unwrap().collect();
        click_trust(cx, &o);
        assert_eq!(label(cx, o.window, "perm-trust-0-state"), "Trusted");
        assert_eq!(
            label(cx, o.window, "perm-trust-0-description"),
            "Its code may run"
        );
        let trusted = cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj(&o)).unwrap());
        assert!(trusted);
        assert!(policy_of(cx, &o).workdir_trusted);
        assert_eq!(std::fs::read_dir(proj(&o)).unwrap().count(), before.len());
        click_trust(cx, &o);
        assert_eq!(label(cx, o.window, "perm-trust-0-state"), "Restricted");
    }

    #[gpui_kit::test]
    fn allow_always_pins_its_rule_to_the_folder(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        let root = proj(&o);
        let shell = o.shell.clone();
        with(cx, o.window, move |w, cx| {
            shell.update(cx, |s, cx| {
                s.add_always_rules(&root, "npm run lint && npm run test", w, cx)
            })
        });
        let text = read(&user_file(&o));
        assert_eq!(text.matches("npm run *").count(), 1, "{text}");
        assert!(text.contains("\"folder\""), "{text}");
        assert_eq!(policy_of(cx, &o).values.allow, ["npm run *"]);
        // Listed at User and at its folder, not at the other one.
        assert_eq!(rules(cx, &o), ["Allow npm run *"]);
        click(cx, o.window, "general-scope-folder-0");
        assert_eq!(rules(cx, &o), ["Allow npm run *"]);
        click(cx, o.window, "general-scope-folder-1");
        assert!(rules(cx, &o).is_empty());
    }
}
