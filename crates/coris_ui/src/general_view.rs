//! Settings › General (`014-settings-general`): startup, files,
//! notifications, new-session defaults and updates, shown and written at the
//! scope the chips select. The rules (values at a scope, where a value comes
//! from, Reset) live in `coris_settings`; this module draws them, runs
//! "Check now", sends system notifications and sweeps merged worktrees.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_agent::{
    NoticeKind, PermissionKind, PermissionOptionKind, RequestId, SessionId, SessionState,
};
use coris_settings::{
    AutoSave, FontSize, NotifyWhen, PixelSize, RunIn, Scope, Settings, SettingsScope, StartupOpen,
    USER_ONLY, UpdateChannel,
};
use coris_workspace::Workspace;
use coris_workspace::updates::UpdateState;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Div, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    deferred, div,
};
use serde_json::{Value, json};

use crate::Shell;
use crate::banner::Handler;
use crate::icons::{Codicon, codicon};
use crate::settings_view::short_path;
use crate::theme::{self, color, size};
use crate::update_model::UpdateModel;
use crate::widgets::{Fonts, chip};

/// Which layer the page shows and writes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GeneralScope {
    #[default]
    User,
    Workspace,
    Folder(PathBuf),
}

impl GeneralScope {
    pub(crate) fn scope(&self) -> Scope<'_> {
        match self {
            Self::User => Scope::User,
            Self::Workspace => Scope::Workspace,
            Self::Folder(root) => Scope::Project(root),
        }
    }

    pub(crate) fn layer(&self) -> SettingsScope {
        match self {
            Self::User => SettingsScope::User,
            Self::Workspace => SettingsScope::Workspace,
            Self::Folder(_) => SettingsScope::Project,
        }
    }
}

/// A system notification, before it is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub sound: bool,
    /// The session it is about; a click brings Coris to it.
    pub session: SessionId,
    /// The permission request "Allow once" answers, where the agent offers
    /// that option (`014` US5.4).
    pub allow_once: Option<RequestId>,
}

/// What the user chose on a system notification. Only Linux shows the
/// buttons that make them.
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeAction {
    Open(SessionId),
    AllowOnce(SessionId, RequestId),
}

/// Shows a [`Notice`]; replaced in tests.
pub type Notifier = Rc<dyn Fn(Notice)>;

/// The page's state, kept by the shell.
pub struct GeneralPage {
    pub scope: GeneralScope,
    location: Option<Entity<InputState>>,
    prefix: Option<Entity<InputState>>,
    agent_menu: bool,
    /// Settings › Agents' "Agent for drafts" menu is open (`031`).
    pub(crate) draft_agent_menu: bool,
    /// The key of the notification row whose menu is open.
    notify_menu: Option<&'static str>,
    pub notifier: Notifier,
    /// Where a notification's choice comes back from the system's thread;
    /// the shell takes it when it starts.
    pub(crate) notice_choices: Option<futures::channel::mpsc::UnboundedReceiver<NoticeAction>>,
    /// A merged-worktree sweep is running.
    pub sweeping: bool,
    subscriptions: Vec<Subscription>,
}

impl Default for GeneralPage {
    fn default() -> Self {
        let (reply, choices) = futures::channel::mpsc::unbounded();
        Self {
            scope: GeneralScope::User,
            location: None,
            prefix: None,
            agent_menu: false,
            draft_agent_menu: false,
            notify_menu: None,
            // Tests never reach the system: a window test's background
            // window would post a real, empty banner for every turn.
            notifier: if cfg!(test) {
                Rc::new(|_| {})
            } else {
                Rc::new(move |notice| send_system_notification(notice, reply.clone()))
            },
            notice_choices: Some(choices),
            sweeping: false,
            subscriptions: Vec::new(),
        }
    }
}

impl GeneralPage {
    pub(crate) fn scope_for_settings(&self) -> Scope<'_> {
        self.scope.scope()
    }

    /// Back to User when the selected folder is no longer in `workspace`.
    pub(crate) fn forget_missing(&mut self, workspace: &Workspace) {
        let gone = match &self.scope {
            GeneralScope::Folder(root) => !workspace.projects.iter().any(|p| &p.root == root),
            GeneralScope::Workspace => workspace.file.is_none(),
            GeneralScope::User => false,
        };
        if gone {
            self.scope = GeneralScope::User;
        }
    }
}

/// Sends through `notify-rust` in the background; an error is dropped
/// (FR-011). Where the system has buttons (Linux), "Allow once" and "Open"
/// answer through `reply`; macOS only shows the notification.
fn send_system_notification(
    notice: Notice,
    reply: futures::channel::mpsc::UnboundedSender<NoticeAction>,
) {
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            static APP: std::sync::Once = std::sync::Once::new();
            APP.call_once(|| {
                let _ = notify_rust::set_application("dev.shoal.Coris");
            });
        }
        let mut notification = notify_rust::Notification::new();
        notification.summary(&notice.title).body(&notice.body);
        if notice.sound {
            #[cfg(target_os = "macos")]
            notification.sound_name("default");
            #[cfg(all(unix, not(target_os = "macos")))]
            notification.sound_name("message-new-instant");
        }
        #[cfg(target_os = "macos")]
        {
            let _ = reply;
            let _ = notification.show();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            if notice.allow_once.is_some() {
                notification.action("allow-once", "Allow once");
            }
            notification.action("default", "Open");
            if let Ok(handle) = notification.show() {
                handle.wait_for_action(|action| {
                    let choice = match (action, notice.allow_once) {
                        ("default", _) => NoticeAction::Open(notice.session.clone()),
                        ("allow-once", Some(request)) => {
                            NoticeAction::AllowOnce(notice.session.clone(), request)
                        }
                        _ => return,
                    };
                    let _ = reply.unbounded_send(choice);
                });
            }
        }
        #[cfg(not(unix))]
        {
            let _ = reply;
            let _ = notification.show();
        }
    });
}

/// The longest description of a request a notification carries.
const NOTICE_LINE_CHARS: usize = 120;

fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
        None => text.to_owned(),
    }
}

fn is_user_only(key: &str) -> bool {
    USER_ONLY
        .iter()
        .any(|k| key == *k || key.strip_prefix(k).is_some_and(|r| r.starts_with('.')))
}

/// How the user quits, which the Confirm before quitting row names.
fn quit_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "Asks before ⌘ Q or Coris › Quit Coris closes every window"
    } else {
        "Asks before File › Exit closes every window"
    }
}

/// "Ctrl S" on Linux, "⌘ S" on macOS.
fn save_keys() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌘ S"
    } else {
        "Ctrl S"
    }
}

/// One row of a section.
pub(crate) struct RowSpec {
    id: &'static str,
    name: &'static str,
    hint: String,
    /// The key the row writes; `None` for the notification rows.
    key: Option<&'static str>,
    control: AnyElement,
    /// Drawn instead of the plain hint (the update result with its link).
    pub(crate) hint_element: Option<AnyElement>,
    /// The dot and the origin text, for a row whose value is not a setting
    /// (Git's user details, `026`).
    pub(crate) marks: Option<(bool, Option<&'static str>)>,
    /// Dimmed: there is nothing to choose.
    pub(crate) disabled: bool,
}

impl RowSpec {
    pub(crate) fn new(
        id: &'static str,
        name: &'static str,
        hint: impl Into<String>,
        key: Option<&'static str>,
        control: AnyElement,
    ) -> Self {
        Self {
            id,
            name,
            hint: hint.into(),
            key,
            control,
            hint_element: None,
            marks: None,
            disabled: false,
        }
    }
}

impl Shell {
    /// The two text fields, read from the selected scope.
    pub(crate) fn init_general(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let location = cx.new(|cx| InputState::new(window, cx));
        let prefix = cx.new(|cx| InputState::new(window, cx));
        let mut subscriptions = Vec::new();
        for (field, key) in [
            (&location, "sessions.worktree_location"),
            (&prefix, "sessions.branch_prefix"),
        ] {
            subscriptions.push(cx.subscribe_in(
                field,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let text = state.read(cx).value().to_string();
                        this.commit_general_field(key, text, window, cx);
                    }
                },
            ));
        }
        self.general.location = Some(location);
        self.general.prefix = Some(prefix);
        self.general.subscriptions = subscriptions;
        self.load_general_fields(window, cx);
    }

    /// Puts the selected scope's values in the text fields.
    fn load_general_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = self
            .settings
            .resolve_at(self.general.scope.scope())
            .sessions;
        for (field, text) in [
            (&self.general.location, sessions.worktree_location),
            (&self.general.prefix, sessions.branch_prefix),
        ] {
            if let Some(field) = field {
                field.update(cx, |f, cx| f.set_value(text, window, cx));
            }
        }
    }

    fn commit_general_field(
        &mut self,
        key: &'static str,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sessions = self
            .settings
            .resolve_at(self.general.scope.scope())
            .sessions;
        let current = match key {
            "sessions.worktree_location" => sessions.worktree_location,
            _ => sessions.branch_prefix,
        };
        if text != current {
            self.write_general(key, Value::String(text), window, cx);
        }
    }

    pub(crate) fn select_general_scope(
        &mut self,
        scope: GeneralScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.general.scope = scope;
        self.general.agent_menu = false;
        self.general.notify_menu = None;
        self.git_page.branches_menu = false;
        self.load_general_fields(window, cx);
        self.read_git_page(window, cx);
        self.read_formatters(cx);
        cx.notify();
    }

    /// Writes `key` at the selected scope and applies it; a failure is shown
    /// and the control keeps the value read back.
    pub(crate) fn write_general(
        &mut self,
        key: &str,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self.general.scope.clone();
        let result = self.write_as_allowed(&scope, |this| {
            this.settings.write(scope.scope(), key, value)
        });
        self.after_general_write(result, window, cx);
    }

    pub(crate) fn reset_general(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let result = self.settings.remove(self.general.scope.scope(), key);
        self.after_general_write(result, window, cx);
        if key.starts_with("sessions.") {
            self.load_general_fields(window, cx);
        }
    }

    pub(crate) fn after_general_write(
        &mut self,
        result: Result<PathBuf, coris_settings::SettingsError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = result {
            crate::toast::show(
                crate::toast::Toast::error(format!("Could not save the setting: {error}")),
                window,
                cx,
            );
        }
        self.apply_settings_change(cx);
        // Word wrap applies to the open files at once.
        self.editors
            .update(cx, |e, cx| e.apply_word_wrap(window, cx));
    }

    /// Sends a system notification when a session's state change deserves
    /// one and its event's setting allows it (`014` US5): "<agent> needs
    /// your approval", "<agent> finished a turn" or "<agent> failed", over
    /// the session's title and, for a request, one line of what it wants.
    pub(crate) fn notify_state_change(
        &mut self,
        id: &SessionId,
        prev: &SessionState,
        next: &SessionState,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = coris_agent::notice_for(prev, next) else {
            return;
        };
        let settings = self.settings.resolve_at(Scope::User).notifications;
        let when = match kind {
            NoticeKind::Approval => settings.needs_you,
            NoticeKind::Finished => settings.finished,
            NoticeKind::Failed => settings.failed,
        };
        if !when.allows(window.is_window_active()) {
            return;
        }
        let Some(session) = self.agents.read(cx).session(id) else {
            return;
        };
        let info = &session.info;
        let question = (kind == NoticeKind::Approval && session.pending_request().is_none())
            .then(|| session.pending_question())
            .flatten();
        let question_what = question.map(|q| {
            let count = session.conversation.pending_questions();
            if count > 1 {
                format!("has {count} questions")
            } else {
                q.title()
            }
        });
        let request = (kind == NoticeKind::Approval)
            .then(|| session.pending_request())
            .flatten();
        // The plan's words stay out of the system (`069` FR-015).
        let plan = request.is_some_and(|r| {
            session
                .conversation
                .waiting_plan()
                .is_some_and(|(_, p)| p.request.as_ref().is_some_and(|p| p.id == r.id))
        });
        let what = match kind {
            NoticeKind::Approval if plan => "has a plan",
            NoticeKind::Approval => question_what.as_deref().unwrap_or("needs your approval"),
            NoticeKind::Finished => "finished a turn",
            NoticeKind::Failed => "failed",
        };
        let mut body = info.title.clone();
        if let Some(request) = request.filter(|_| !plan) {
            // One line of what it wants, never output or file text (FR-014).
            let wants = match &request.command {
                Some(command) => format!("wants to run {command}"),
                None => request.title.clone(),
            };
            let line = wants.lines().next().unwrap_or_default();
            body = format!("{body} \u{b7} {}", truncate_chars(line, NOTICE_LINE_CHARS));
        }
        if let Some(question) = question {
            // The headers only, never the options or what was typed.
            let headers = question.headers().join(", ");
            if !headers.is_empty() {
                body = format!(
                    "{body} \u{b7} {}",
                    truncate_chars(&headers, NOTICE_LINE_CHARS)
                );
            }
        }
        let allow_once = request
            .filter(|r| {
                // A plan is approved where it can be read (`069` FR-002).
                r.kind != PermissionKind::Plan
                    && r.options
                        .iter()
                        .any(|o| o.kind == PermissionOptionKind::AllowOnce)
            })
            .map(|r| r.id);
        let notice = Notice {
            title: format!("{} {what}", info.agent_name),
            body,
            sound: settings.sound,
            session: id.clone(),
            allow_once,
        };
        (self.general.notifier)(notice);
    }

    /// A choice made on a system notification: Open brings Coris to the
    /// session; Allow once answers the request with the agent's allow-once
    /// option only if it is still pending (FR-013), leaving Coris where it
    /// is.
    pub(crate) fn notice_action(
        &mut self,
        action: NoticeAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            NoticeAction::Open(id) => {
                window.activate_window();
                self.select_session(&id, window, cx);
                self.focus_question(&id, window, cx);
                self.reveal_plan(&id, cx);
            }
            NoticeAction::AllowOnce(id, request) => {
                let agents = self.agents.read(cx);
                let option = agents
                    .session(&id)
                    .and_then(|s| s.conversation.permission(request))
                    .filter(|r| r.kind != PermissionKind::Plan)
                    .and_then(|r| {
                        r.options
                            .iter()
                            .find(|o| o.kind == PermissionOptionKind::AllowOnce)
                    })
                    .map(|o| o.id.clone());
                if let Some(option) = option {
                    agents.decide(&id, request, &option);
                }
            }
        }
    }

    /// Removes the worktrees of sessions whose branch was merged into their
    /// base, when they are clean and not running and their folder has
    /// Remove worktree after merge on; the branch is kept (R10). Each removal
    /// is reported in a toast.
    pub(crate) fn sweep_merged_worktrees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use coris_git::Repository as _;
        if self.general.sweeping {
            return;
        }
        let infos: Vec<_> = self
            .agents
            .read(cx)
            .sessions()
            .iter()
            .map(|view| view.info.clone())
            .collect();
        // Every candidate is checked: a merged one offers Archive (`065`
        // US3.1); only those whose folder asks for it are removed.
        let reopened = self.agents.read(cx).reopened.clone();
        let candidates: Vec<_> = coris_agent::worktrees_to_check(&infos)
            .into_iter()
            .map(|c| {
                // A background task may work in it (`073`).
                let used = self
                    .agents
                    .read(cx)
                    .ending_tasks(std::slice::from_ref(&c.id));
                let remove = !reopened.contains(&c.id)
                    && used.is_none()
                    && self
                        .settings
                        .resolve(Some(&c.folder))
                        .sessions
                        .remove_after_merge;
                (c, remove)
            })
            .collect();
        if candidates.is_empty() {
            return;
        }
        self.general.sweeping = true;
        let task = cx.background_executor().spawn(async move {
            let mut merged = Vec::new();
            let mut removed = Vec::new();
            for (c, remove) in candidates {
                let Ok(repo) = coris_git::GitRepository::open(&c.project) else {
                    continue;
                };
                if !repo.is_merged(&c.branch, &c.base).unwrap_or(false) {
                    continue;
                }
                merged.push(c.id.clone());
                if remove && repo.remove_worktree(&c.worktree).is_ok() {
                    removed.push(c);
                }
            }
            (merged, removed)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (merged, removed) = task.await;
            this.update_in(cx, |this, window, cx| {
                this.general.sweeping = false;
                this.agents
                    .update(cx, |a, _| a.merged.extend(merged.iter().cloned()));
                for c in removed {
                    let folder = c
                        .folder
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    crate::toast::show(
                        crate::toast::Toast::done(format!(
                            "Removed the worktree of {} in {folder}: {} was merged into {}",
                            c.agent_name, c.branch, c.base
                        ))
                        .wrap(),
                        window,
                        cx,
                    );
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// "Check now": the app's update model checks, and every window shows
    /// the result.
    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.resolve_at(Scope::User).updates;
        if let Some(model) = UpdateModel::global(cx) {
            model.update(cx, |model, cx| model.check(true, &settings, cx));
        }
    }

    /// The page.
    pub(crate) fn general_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let scope = self.general.scope.clone();
        let s = self.settings.resolve_at(scope.scope());

        let startup = self.general_section(
            "startup",
            "STARTUP · USER ONLY",
            vec![
                RowSpec::new(
                    "start",
                    "When Coris starts",
                    match s.startup.open {
                        StartupOpen::Last => "Opens your last workspace",
                        StartupOpen::Welcome => "Shows recent workspaces",
                    },
                    Some("startup.open"),
                    self.segmented(
                        "start",
                        "startup.open",
                        &[
                            ("Reopen last workspace", json!("last")),
                            ("Welcome", json!("welcome")),
                        ],
                        usize::from(s.startup.open == StartupOpen::Welcome),
                        cx,
                    ),
                ),
                self.switch_row(
                    "restore",
                    "Restore sessions",
                    "Reopened sessions are paused until you resume them",
                    "startup.restore_sessions",
                    s.startup.restore_sessions,
                    cx,
                ),
                self.switch_row(
                    "confirm-quit",
                    "Confirm before quitting",
                    quit_hint(),
                    "startup.confirm_quit",
                    s.startup.confirm_quit,
                    cx,
                ),
            ],
            cx,
        );
        let mut files = vec![
            RowSpec::new(
                "save",
                "Auto save",
                match s.editor.auto_save {
                    AutoSave::Off => format!("Saved when you press {}", save_keys()),
                    AutoSave::AfterDelay => "Saved 1 s after you stop typing".into(),
                    AutoSave::OnFocusChange => "Saved when the tab loses focus".into(),
                },
                Some("editor.auto_save"),
                self.segmented(
                    "save",
                    "editor.auto_save",
                    &[
                        ("Off", json!("off")),
                        ("After delay", json!("after_delay")),
                        ("On focus change", json!("on_focus_change")),
                    ],
                    match s.editor.auto_save {
                        AutoSave::Off => 0,
                        AutoSave::AfterDelay => 1,
                        AutoSave::OnFocusChange => 2,
                    },
                    cx,
                ),
            ),
            self.switch_row(
                "format",
                "Format on save",
                "Language server, if no project formatter is on",
                "editor.format_on_save",
                s.editor.format_on_save,
                cx,
            ),
            self.switch_row(
                "ignore",
                "Hide ignored files",
                "Entries matched by .gitignore are left out of Files, not dimmed",
                "files.hide_ignored",
                s.files.hide_ignored,
                cx,
            ),
            self.switch_row(
                "search-ignore",
                "Use ignore files in search",
                "Search and Go to File skip entries matched by .gitignore",
                "search.use_ignore_files",
                s.search.use_ignore_files,
                cx,
            ),
            self.switch_row(
                "confirm",
                "Confirm before closing unsaved tabs",
                "Shows the Save changes dialog",
                "editor.confirm_close_unsaved",
                s.editor.confirm_close_unsaved,
                cx,
            ),
            self.switch_row(
                "wrap",
                "Word wrap",
                "Long lines wrap at the edge of the editor (Alt Z)",
                "editor.word_wrap",
                s.editor.word_wrap,
                cx,
            ),
            self.switch_row(
                "preview",
                "Markdown preview",
                "Markdown files opened from Files or Changes show rendered",
                "editor.markdown_preview",
                s.editor.markdown_preview,
                cx,
            ),
        ];
        if let Some(row) = self.formatter_row(cx) {
            // Under "Format on save".
            files.insert(2, row);
        }
        let files = self.general_section("files", "FILES", files, cx);
        let notifications = self.general_section(
            "notifications",
            "NOTIFICATIONS · USER ONLY",
            vec![
                self.notify_row(
                    "needs-you",
                    "Agent needs you",
                    "A session asks for permission or asks a question",
                    "notifications.needs_you",
                    s.notifications.needs_you,
                    cx,
                ),
                self.notify_row(
                    "finished",
                    "Agent finished a turn",
                    "A session's turn ends",
                    "notifications.finished",
                    s.notifications.finished,
                    cx,
                ),
                self.notify_row(
                    "failed",
                    "Agent failed",
                    "A session stops on an error",
                    "notifications.failed",
                    s.notifications.failed,
                    cx,
                ),
                self.notify_row(
                    "pull-request",
                    "Pull request needs you",
                    "A check failed, changes were requested, or it was merged",
                    "notifications.pull_request",
                    s.notifications.pull_request,
                    cx,
                ),
                self.switch_row(
                    "sound",
                    "Play a sound",
                    "With every system notification",
                    "notifications.sound",
                    s.notifications.sound,
                    cx,
                ),
            ],
            cx,
        );
        // What the agent suggests costs the user's plan, so a workspace
        // cannot turn it on (`059` US4).
        let chat = self.general_section(
            "chat",
            "CHAT · USER ONLY",
            vec![self.switch_row(
                "suggest-next",
                "Suggest the next message",
                "One small extra request after each turn",
                "chat.suggest_next",
                s.chat.suggest_next,
                cx,
            )],
            cx,
        );
        let sessions = self.general_section(
            "sessions",
            "NEW SESSIONS",
            vec![
                RowSpec::new(
                    "agent",
                    "Default agent",
                    "Preselected in New session and in the composer",
                    Some("sessions.default_agent"),
                    self.agent_control(&s, cx),
                ),
                RowSpec::new(
                    "run",
                    "Run in",
                    match s.sessions.run_in {
                        RunIn::Worktree => "On its own branch and directory",
                        RunIn::Folder => "Directly in your working tree",
                    },
                    Some("sessions.run_in"),
                    self.segmented(
                        "run",
                        "sessions.run_in",
                        &[
                            ("New worktree", json!("worktree")),
                            ("The folder itself", json!("folder")),
                        ],
                        usize::from(s.sessions.run_in == RunIn::Folder),
                        cx,
                    ),
                ),
                RowSpec::new(
                    "location",
                    "Worktree location",
                    "One directory per session",
                    Some("sessions.worktree_location"),
                    field("general-field-location", self.general.location.as_ref(), cx),
                ),
                RowSpec::new(
                    "prefix",
                    "Branch prefix",
                    "Prefix for branches an agent creates",
                    Some("sessions.branch_prefix"),
                    field("general-field-prefix", self.general.prefix.as_ref(), cx),
                ),
                self.switch_row(
                    "clean",
                    "Remove worktree after merge",
                    "The branch is kept until you delete it",
                    "sessions.remove_after_merge",
                    s.sessions.remove_after_merge,
                    cx,
                ),
            ],
            cx,
        );
        let fonts = self.general_section(
            "fonts",
            "FONTS",
            vec![
                self.font_size_row(
                    "editor-font",
                    "Editor font size",
                    "Text of open files",
                    "editor.font_size",
                    s.editor.font_size,
                    cx,
                ),
                self.font_size_row(
                    "terminal-font",
                    "Terminal font size",
                    "User only",
                    "terminal.font_size",
                    s.terminal.font_size,
                    cx,
                ),
                self.font_size_row(
                    "chat-font",
                    "Chat font size",
                    "Messages; the composer is 1 px larger",
                    "chat.font_size",
                    s.chat.font_size,
                    cx,
                ),
            ],
            cx,
        );
        let updates = self.general_section(
            "updates",
            "UPDATES AND PRIVACY · USER ONLY",
            vec![
                self.channel_row(&s, cx),
                self.switch_row(
                    "auto-update",
                    "Check for updates automatically",
                    "Off: Coris never checks on its own",
                    "updates.auto_check",
                    s.updates.auto_check,
                    cx,
                ),
            ],
            cx,
        );
        let command_line = self.general_section(
            "command-line",
            "COMMAND LINE \u{b7} USER ONLY",
            vec![self.command_row(cx)],
            cx,
        );

        let note = match &scope {
            GeneralScope::User => "Your defaults. A workspace or folder can override the settings \
                                   that are not marked “user only”."
                .to_owned(),
            GeneralScope::Workspace => {
                "Showing what applies to this workspace. A dot marks a setting changed here."
                    .to_owned()
            }
            GeneralScope::Folder(root) => format!(
                "Showing what applies to {}. A dot marks a setting changed here.",
                self.folder_name(root)
            ),
        };
        let error = self.settings.file(scope.scope()).and_then(|file| {
            self.settings
                .errors()
                .into_iter()
                .find(|e| e.path == file)
                .map(|e| format!("{}:{}: {}", short_path(&e.path), e.line, e.message))
        });

        div()
            .id("general-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(self.scope_row(cx))
            .child(
                div()
                    .id("general-scope-note")
                    .mt(size(-theme::GENERAL_GAP + theme::SPACE_8))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(note.clone())
                    .child(note)
                    .test_support(),
            )
            .child(crate::settings_view::section_head(
                "General",
                "How Coris starts, saves files, runs new sessions and tells you when an agent needs you.",
            ))
            .children(error.map(|text| {
                div()
                    .id("general-error")
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
            }))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::GENERAL_COLUMN_GAP))
                    .child(column([startup, files, notifications, chat]))
                    .child(column([sessions, fonts, updates, command_line])),
            )
            .test_support()
            .into_any_element()
    }

    pub(crate) fn folder_name(&self, root: &Path) -> String {
        self.workspace
            .projects
            .iter()
            .find(|p| p.root == root)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| root.display().to_string())
    }

    pub(crate) fn scope_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let has_file = self.settings.file(Scope::Workspace).is_some();
        let mut chips: Vec<(String, String, GeneralScope, bool)> = vec![
            (
                "general-scope-user".into(),
                "User".into(),
                GeneralScope::User,
                true,
            ),
            (
                "general-scope-workspace".into(),
                "Workspace".into(),
                GeneralScope::Workspace,
                has_file,
            ),
        ];
        for (i, project) in self.workspace.projects.iter().enumerate() {
            chips.push((
                format!("general-scope-folder-{i}"),
                project.name.clone(),
                GeneralScope::Folder(project.root.clone()),
                project.available,
            ));
        }
        let current = self.general.scope.clone();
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
            .children(chips.into_iter().map(|(id, text, scope, enabled)| {
                let selected = scope == current;
                let workspace_chip = scope == GeneralScope::Workspace;
                chip()
                    .id(SharedString::from(id))
                    .h(size(theme::FIELD_HEIGHT))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .text_size(theme::text(theme::TEXT_SM))
                    .when(selected, |c| {
                        c.border_color(color(theme::PRIMARY))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                    })
                    .when(!enabled, |c| c.text_color(color(theme::SUBTLE)))
                    .when(enabled && !selected, |c| c.cursor_pointer())
                    .aria_label(text.clone())
                    .aria_selected(selected)
                    .when(!enabled, |c| c.aria_description("disabled"))
                    .child(text)
                    .when(enabled, |c| {
                        c.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.select_general_scope(scope.clone(), window, cx)
                        }))
                    })
                    .when(!enabled && workspace_chip, |c| {
                        c.tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Save the workspace to keep workspace settings",
                            )
                            .build(window, cx)
                        })
                    })
                    .test_support()
            }))
    }

    /// A caption and a card; a user-only section is locked at a wider scope.
    pub(crate) fn general_section(
        &self,
        id: &'static str,
        caption: &'static str,
        rows: Vec<RowSpec>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let user_only = caption.ends_with("USER ONLY");
        let locked = user_only && self.general.scope != GeneralScope::User;
        let mut card = div()
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::PANEL))
            .overflow_hidden()
            .when(locked, |c| {
                c.opacity(theme::GENERAL_LOCKED_OPACITY).occlude()
            });
        for (i, spec) in rows.into_iter().enumerate() {
            card = card.child(self.general_row(spec, i == 0, locked, cx));
        }
        div()
            .id(SharedString::from(format!("general-section-{id}")))
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_CAPTION_GAP))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_XS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::MUTED))
                    .child(caption)
                    .when(locked, |c| {
                        c.child(
                            div()
                                .id(SharedString::from(format!("general-lock-{id}")))
                                .flex()
                                .child(codicon(Codicon::Lock, theme::GENERAL_LOCK, theme::SUBTLE))
                                .test_support(),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id(SharedString::from(format!("general-change-in-user-{id}")))
                                .text_size(theme::text(theme::TEXT_SM))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(color(theme::PRIMARY))
                                .cursor_pointer()
                                .child("Change in User settings")
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.select_general_scope(GeneralScope::User, window, cx)
                                }))
                                .test_support(),
                        )
                    }),
            )
            .child(card)
            .test_support()
            .into_any_element()
    }

    pub(crate) fn general_row(
        &self,
        spec: RowSpec,
        first: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scope = &self.general.scope;
        // A text size follows Appearance until a layer sets it (`016`).
        let follows = |key: &str| key.ends_with(".font_size");
        // Where the value comes from, for a layered key at a wider scope and
        // for a text size at any.
        let origin = spec
            .key
            .filter(|key| match scope {
                GeneralScope::User => follows(key),
                _ => !is_user_only(key),
            })
            .map(|key| (key, self.settings.origin(scope.scope(), key)));
        let here = origin.is_some_and(|(_, o)| o == Some(scope.layer()));
        let from = origin.filter(|_| !here).map(|(key, o)| match o {
            Some(SettingsScope::Workspace) => "From Workspace",
            None if follows(key) => "From Appearance",
            _ => "From User",
        });
        let (here, from) = spec.marks.unwrap_or((here, from));
        let reset_key = origin.filter(|_| here).map(|(key, _)| key);
        let id = spec.id;
        let hint_label = spec.hint.clone();
        let name = div().child(spec.name).children(from.map(|text| {
            div()
                .id(SharedString::from(format!("general-from-{id}")))
                .text_size(theme::text(theme::GENERAL_FROM_SIZE))
                .text_color(color(theme::SUBTLE))
                .aria_label(text)
                .child(text)
                .test_support()
        }));
        let hint = spec.hint_element.unwrap_or_else(|| row_hint(spec.hint));
        setting_row(format!("general-row-{id}"), first, name, hint)
            .when(spec.disabled, |r| r.opacity(theme::GENERAL_LOCKED_OPACITY))
            .when(here, |r| {
                r.child(
                    div()
                        .id(SharedString::from(format!("general-dot-{id}")))
                        .absolute()
                        .left(size(theme::GENERAL_DOT_LEFT))
                        .top(
                            (theme::room_for_two(theme::GENERAL_ROW_HEIGHT)
                                - size(theme::GENERAL_DOT))
                                / 2.,
                        )
                        .size(size(theme::GENERAL_DOT))
                        .rounded_full()
                        .bg(color(theme::PRIMARY))
                        .test_support(),
                )
            })
            .children(reset_key.filter(|_| !locked).map(|key| {
                chip()
                    .id(SharedString::from(format!("general-reset-{id}")))
                    .cursor_pointer()
                    .child("Reset")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.reset_general(key, window, cx)
                    }))
                    .test_support()
            }))
            .child(spec.control)
            .aria_label(hint_label)
            .test_support()
            .into_any_element()
    }

    fn segmented(
        &self,
        id: &'static str,
        key: &'static str,
        options: &[(&'static str, Value)],
        chosen: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = !is_user_only(key) || self.general.scope == GeneralScope::User;
        let labels: Vec<_> = options.iter().map(|(text, _)| *text).collect();
        let values: Vec<_> = options.iter().map(|(_, value)| value.clone()).collect();
        let pick = enabled.then_some(
            move |this: &mut Self, at: usize, window: &mut Window, cx: &mut Context<Self>| {
                this.write_general(key, values[at].clone(), window, cx)
            },
        );
        segments(&format!("general-{id}"), &labels, chosen, pick, cx)
    }

    pub(crate) fn switch_row(
        &self,
        id: &'static str,
        name: &'static str,
        hint: &'static str,
        key: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> RowSpec {
        let enabled = !is_user_only(key) || self.general.scope == GeneralScope::User;
        let label = if on { "On" } else { "Off" };
        let control = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_8))
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(label),
            )
            .child(
                switch(format!("general-switch-{id}"), on)
                    .when(enabled, |s| {
                        s.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.write_general(key, Value::Bool(!on), window, cx)
                            },
                        ))
                    })
                    .test_support(),
            )
            .into_any_element();
        RowSpec::new(id, name, hint, Some(key), control)
    }

    /// The size between − and +, which write it one pixel smaller or larger
    /// within [`FontSize::MIN`] and [`FontSize::MAX`].
    fn font_size_row(
        &self,
        id: &'static str,
        name: &'static str,
        hint: &'static str,
        key: &'static str,
        current: FontSize,
        cx: &mut Context<Self>,
    ) -> RowSpec {
        let enabled = !is_user_only(key) || self.general.scope == GeneralScope::User;
        let write = enabled.then_some(
            move |this: &mut Self, px: u16, window: &mut Window, cx: &mut Context<Self>| {
                this.write_general(key, json!(px), window, cx)
            },
        );
        let control = stepper(&format!("general-{id}"), name, current, write, cx);
        RowSpec::new(id, name, hint, Some(key), control)
    }

    /// The Default agent chip and its menu of the registry's agents.
    fn agent_control(&self, s: &Settings, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.agents.read(cx).registry().entries().to_vec();
        let current = s.sessions.default_agent.clone();
        let name = entries
            .iter()
            .find(|e| e.definition.id == current)
            .map_or_else(|| current.clone(), |e| e.definition.name.clone());
        let open = self.general.agent_menu;
        div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_chip("general-agent", name)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.general.agent_menu = !this.general.agent_menu;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    div()
                        .id("general-agent-menu")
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
                        .text_size(theme::text(theme::TEXT_BASE))
                        .children(entries.into_iter().map(|entry| {
                            let id = entry.definition.id.clone();
                            let missing =
                                matches!(entry.installed, coris_agent::Installed::Missing { .. });
                            let checked = id == current;
                            div()
                                .id(SharedString::from(format!("general-agent-{id}")))
                                .h(size(theme::MENU_ITEM_HEIGHT))
                                .px(size(theme::SPACE_12))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|r| r.bg(color(theme::SELECTED)))
                                .text_color(color(if missing {
                                    theme::SUBTLE
                                } else {
                                    theme::FOREGROUND_BRIGHT
                                }))
                                .aria_label(entry.definition.name.clone())
                                .aria_selected(checked)
                                .when(missing, |r| r.aria_description("not installed"))
                                .child(div().flex_1().child(entry.definition.name.clone()))
                                .child(div().text_color(color(theme::SUCCESS)).child(if checked {
                                    "\u{2713}"
                                } else {
                                    ""
                                }))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.general.agent_menu = false;
                                    this.write_general(
                                        "sessions.default_agent",
                                        Value::String(id.clone()),
                                        window,
                                        cx,
                                    )
                                }))
                                .test_support()
                        }))
                        .test_support(),
                ))
            })
            .into_any_element()
    }

    /// One event's system notification: Always / When Coris is in the
    /// background / Never, from a dropdown chip (`014` US5.1).
    fn notify_row(
        &self,
        id: &'static str,
        name: &'static str,
        hint: &'static str,
        key: &'static str,
        value: NotifyWhen,
        cx: &mut Context<Self>,
    ) -> RowSpec {
        const CHOICES: [(NotifyWhen, &str, &str); 3] = [
            (NotifyWhen::Always, "always", "Always"),
            (
                NotifyWhen::Background,
                "background",
                "When Coris is in the background",
            ),
            (NotifyWhen::Never, "never", "Never"),
        ];
        let label = |when: NotifyWhen| CHOICES.iter().find(|c| c.0 == when).map_or("", |c| c.2);
        let open = self.general.notify_menu == Some(key);
        let chip_id = SharedString::from(format!("general-{id}-chip"));
        let control = div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_chip(chip_id, label(value).into())
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.general.agent_menu = false;
                        this.general.notify_menu =
                            (this.general.notify_menu != Some(key)).then_some(key);
                        cx.notify();
                    }))
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    div()
                        .id(SharedString::from(format!("general-{id}-menu")))
                        .absolute()
                        .top(size(theme::FIELD_HEIGHT + theme::SPACE_4))
                        .right_0()
                        .w(size(theme::GENERAL_NOTIFY_MENU_WIDTH))
                        .py(size(theme::MENU_PADDING))
                        .flex()
                        .flex_col()
                        .rounded(size(theme::RADIUS_CARD))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::ELEVATED))
                        .shadow_lg()
                        .occlude()
                        .text_size(theme::text(theme::TEXT_BASE))
                        .children(CHOICES.iter().map(|&(when, json_value, text)| {
                            let checked = when == value;
                            div()
                                .id(SharedString::from(format!("general-{id}-{json_value}")))
                                .h(size(theme::MENU_ITEM_HEIGHT))
                                .px(size(theme::SPACE_12))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|r| r.bg(color(theme::SELECTED)))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .aria_selected(checked)
                                .child(div().flex_1().child(text))
                                .child(div().text_color(color(theme::SUCCESS)).child(if checked {
                                    "\u{2713}"
                                } else {
                                    ""
                                }))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.general.notify_menu = None;
                                    this.write_general(key, json!(json_value), window, cx)
                                }))
                                .test_support()
                        }))
                        .test_support(),
                ))
            })
            .into_any_element();
        RowSpec::new(id, name, hint, Some(key), control)
    }

    /// Update channel: the running version or the check's result, the
    /// state's actions (`045` User Story 4), Stable / Preview, and "Check
    /// now".
    /// The state of the `coris` command and what can be done about it
    /// (`058` User Story 3).
    fn command_row(&self, cx: &mut Context<Self>) -> RowSpec {
        use crate::command_link;
        let link = command_link::link(cx);
        let (hint, state) = link.map(command_link::row_texts).unwrap_or_default();
        let button = if command_link::can_uninstall(cx) {
            Some((
                "Uninstall",
                command_link::uninstall as fn(&mut Window, &mut gpui_kit::App),
            ))
        } else {
            let install = link.is_some() && !command_link::is_installed(cx);
            install.then_some(("Install", command_link::install as _))
        };
        let enabled = self.general.scope == GeneralScope::User;
        let control = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_10))
            .children(state.map(|text| {
                div()
                    .id("general-command-state")
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::SUCCESS))
                    .aria_label(text)
                    .child(text)
                    .test_support()
            }))
            .children(button.map(|(label, run)| {
                chip()
                    .id("general-command-button")
                    .h(size(theme::FIELD_HEIGHT))
                    .px(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_BUTTON))
                    .text_size(theme::text(theme::TEXT_SM))
                    .aria_label(label)
                    .child(label)
                    .when(enabled, |c| {
                        c.cursor_pointer()
                            .on_click(move |_: &ClickEvent, window, cx| run(window, cx))
                    })
                    .test_support()
            }))
            .into_any_element();
        RowSpec::new("command", "coris command in PATH", hint, None, control)
    }

    fn channel_row(&self, s: &Settings, cx: &mut Context<Self>) -> RowSpec {
        let (text, link, state) = match UpdateModel::global(cx) {
            Some(model) => {
                let model = model.read(cx);
                let link = match &model.state {
                    UpdateState::Available { offer, .. } => {
                        Some((offer.version.clone(), offer.page_url.clone()))
                    }
                    _ => None,
                };
                (model.hint(), link, model.state.clone())
            }
            None => (
                format!("Coris {}", crate::update_model::CURRENT),
                None,
                UpdateState::Idle,
            ),
        };
        let hint = div()
            .flex()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .whitespace_nowrap()
            .overflow_hidden();
        let hint = match link {
            Some((version, url)) => hint
                .child("Coris")
                .child(
                    div()
                        .id("general-release-link")
                        .text_color(color(theme::PRIMARY))
                        .cursor_pointer()
                        .aria_label(url.clone())
                        .child(version)
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)))
                        .test_support(),
                )
                .child("is available"),
            None => hint.child(text.clone()),
        };
        let enabled = self.general.scope == GeneralScope::User;
        let button = |id: &'static str, label: &'static str, run: Handler| {
            chip()
                .id(id)
                .h(size(theme::FIELD_HEIGHT))
                .px(size(theme::SPACE_10))
                .rounded(size(theme::RADIUS_BUTTON))
                .text_size(theme::text(theme::TEXT_SM))
                .child(label)
                .when(enabled, |c| {
                    c.cursor_pointer()
                        .on_click(move |_: &ClickEvent, window, cx| run(window, cx))
                })
                .test_support()
        };
        let on_model = |f: fn(&mut UpdateModel, &mut Context<UpdateModel>)| -> Handler {
            Rc::new(move |_, cx| {
                if let Some(model) = UpdateModel::global(cx) {
                    model.update(cx, f);
                }
            })
        };
        let mut actions = Vec::new();
        let offered = match &state {
            UpdateState::Available { offer, download } => {
                if *download {
                    actions.push(button(
                        "general-update-download",
                        "Update",
                        on_model(UpdateModel::download_offered),
                    ));
                }
                Some(offer)
            }
            UpdateState::Ready { offer } => {
                actions.push(button(
                    "general-update-restart",
                    "Restart to update",
                    // Outside this view: the quit flow updates it.
                    Rc::new(|_, cx| cx.defer(crate::windows::restart_for_update)),
                ));
                Some(offer)
            }
            _ => None,
        };
        if let Some(offer) = offered {
            let url = offer.page_url.clone();
            actions.push(button(
                "general-update-notes",
                "Release notes",
                Rc::new(move |_, cx| cx.open_url(&url)),
            ));
            actions.push(button(
                "general-update-skip",
                "Skip this version",
                on_model(UpdateModel::skip_version),
            ));
        }
        let check_now = cx.entity().downgrade();
        let control = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_8))
            .children(actions)
            .child(self.segmented(
                "channel",
                "updates.channel",
                &[("Stable", json!("stable")), ("Preview", json!("preview"))],
                usize::from(s.updates.channel == UpdateChannel::Preview),
                cx,
            ))
            .child(button(
                "general-check-now",
                "Check now",
                Rc::new(move |_, cx| {
                    check_now
                        .update(cx, |this, cx| this.check_for_updates(cx))
                        .ok();
                }),
            ))
            .into_any_element();
        let mut spec = RowSpec::new(
            "channel",
            "Update channel",
            text,
            Some("updates.channel"),
            control,
        );
        spec.hint_element = Some(hint.into_any_element());
        spec
    }
}

pub(crate) fn column<const N: usize>(sections: [AnyElement; N]) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(size(theme::GENERAL_SECTION_GAP))
        .children(sections)
}

/// A row of a settings card: a name above its hint. The caller adds the
/// control at its end.
pub(crate) fn setting_row(id: String, first: bool, name: Div, hint: AnyElement) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .relative()
        .h(theme::room_for_two(theme::GENERAL_ROW_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::GENERAL_ROW_GAP))
        .pl(size(theme::GENERAL_ROW_PADDING_LEFT))
        .pr(size(theme::GENERAL_ROW_PADDING_RIGHT))
        .when(!first, |r| {
            r.border_t_1().border_color(color(theme::BORDER))
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    name.flex()
                        .items_baseline()
                        .gap(size(theme::SPACE_6))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(color(theme::FOREGROUND_BRIGHT)),
                )
                .child(hint),
        )
}

/// The plain hint of a [`setting_row`].
pub(crate) fn row_hint(text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
        .into_any_element()
}

/// Choices side by side, the one at `chosen` lit, `<id>-<n>` each. `pick`
/// gets the one clicked; without it they are only shown.
pub(crate) fn segments(
    id: &str,
    options: &[&'static str],
    chosen: usize,
    pick: Option<impl Fn(&mut Shell, usize, &mut Window, &mut Context<Shell>) + Clone + 'static>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    div()
        .flex()
        .flex_shrink_0()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .overflow_hidden()
        .children(options.iter().enumerate().map(|(i, text)| {
            let active = i == chosen;
            div()
                .id(SharedString::from(format!("{id}-{i}")))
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
                    s.bg(color(theme::SELECTED))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                })
                .when(!active, |s| s.text_color(color(theme::MUTED)))
                .aria_label(*text)
                .aria_selected(active)
                .child(*text)
                .when_some(pick.clone().filter(|_| !active), |s, pick| {
                    s.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| pick(this, i, window, cx),
                    ))
                })
                .test_support()
        }))
        .into_any_element()
}

/// A size of `name` between − and +: `<id>-decrease`, `<id>` and
/// `<id>-increase`. They give `write` one pixel less or more, within the
/// range of the size; without it the size is only shown.
pub(crate) fn stepper<const MIN: u16, const MAX: u16>(
    id: &str,
    name: &str,
    current: PixelSize<MIN, MAX>,
    write: Option<impl Fn(&mut Shell, u16, &mut Window, &mut Context<Shell>) + Clone + 'static>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let px = current.px();
    let step =
        |text: &'static str, label: &'static str, to: u16, cx: &mut Context<Shell>| {
            let write = write.clone().filter(|_| to != px);
            div()
                .id(SharedString::from(format!("{id}-{}", label.to_lowercase())))
                .h(theme::room(theme::GENERAL_SEGMENT_HEIGHT, theme::TEXT_BASE))
                .px(size(theme::SPACE_10))
                .flex()
                .items_center()
                .text_color(color(if write.is_some() {
                    theme::FOREGROUND_BRIGHT
                } else {
                    theme::SUBTLE
                }))
                .aria_label(format!("{label} {}", name.to_lowercase()))
                .child(text)
                .when_some(write, |s, write| {
                    s.cursor_pointer().on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| write(this, to, window, cx),
                    ))
                })
                .test_support()
        };
    let less = PixelSize::<MIN, MAX>::new(px.saturating_sub(1)).px();
    let more = PixelSize::<MIN, MAX>::new(px + 1).px();
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .overflow_hidden()
        .text_size(theme::text(theme::TEXT_SM))
        .child(step("\u{2212}", "Decrease", less, cx))
        .child(
            div()
                .id(SharedString::from(id.to_owned()))
                .w(size(theme::GENERAL_FONT_SIZE_WIDTH))
                .h(theme::room(theme::GENERAL_SEGMENT_HEIGHT, theme::TEXT_SM))
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_r_1()
                .border_color(color(theme::BORDER_STRONG))
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .aria_label(px.to_string())
                .child(px.to_string())
                .test_support(),
        )
        .child(step("+", "Increase", more, cx))
        .into_any_element()
}

/// A switch, on or off; the caller makes it act.
pub(crate) fn switch(id: String, on: bool) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .w(size(theme::GENERAL_SWITCH_WIDTH))
        .h(size(theme::GENERAL_SWITCH_HEIGHT))
        .flex_shrink_0()
        .rounded(size(theme::GENERAL_SWITCH_HEIGHT / 2.))
        .px(size(theme::SPACE_2))
        .flex()
        .items_center()
        .bg(color(if on {
            theme::SUCCESS
        } else {
            theme::BORDER_STRONG
        }))
        .when(on, |s| s.justify_end())
        .child(
            div()
                .size(size(theme::GENERAL_SWITCH_KNOB))
                .rounded_full()
                .bg(color(theme::FOREGROUND_BRIGHT)),
        )
        .aria_label(if on { "On" } else { "Off" })
}

/// A chip with "▾", 26 high.
pub(crate) fn dropdown_chip(
    id: impl Into<gpui_kit::ElementId>,
    text: String,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    chip()
        .id(id)
        .h(size(theme::FIELD_HEIGHT))
        .px(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .aria_label(text.clone())
        .child(text)
        .child(arrow())
}

/// What a chip that opens a menu ends with.
pub(crate) fn arrow() -> Div {
    div().text_color(color(theme::MUTED)).child("▾")
}

/// A 190×26 text field in the code font.
pub(crate) fn field(
    id: &'static str,
    state: Option<&Entity<InputState>>,
    cx: &Context<Shell>,
) -> AnyElement {
    let mono = cx.global::<Fonts>().mono.clone();
    div()
        .id(id)
        .w(size(theme::GENERAL_FIELD_WIDTH))
        .h(size(theme::FIELD_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .px(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .font_family(mono)
        .text_size(theme::code(theme::TEXT_SM))
        .children(state.map(|state| Input::new(state).appearance(false).px_0()))
        .test_support()
        .into_any_element()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use coris_workspace::Workspace;
    use gpui_kit::Focusable as _;
    use gpui_kit::TestAppContext;
    use gpui_kit::px;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::Boot;

    /// A saved workspace with the folders `proj` and `other`: `user` is the
    /// user's `settings.json`, `workspace` the file's `settings`, and `proj`
    /// the first folder's own settings (empty: none).
    pub(crate) fn open_two(
        cx: &mut TestAppContext,
        user: &str,
        workspace: serde_json::Value,
        proj: &str,
    ) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        for name in ["proj", "other"] {
            let root = dir.path().join(name);
            write(&root, ".gitignore", "target/\n");
            write(&root, "target/app", "");
            write(&root, "src/main.rs", "");
        }
        if !proj.is_empty() {
            write(&dir.path().join("proj"), ".coris/settings.json", proj);
        }
        if !user.is_empty() {
            write(&dir.path().join("user"), "settings.json", user);
        }
        let file = dir.path().join("w.coris-workspace");
        let text = json!({
            "folders": [{ "path": "proj" }, { "path": "other" }],
            "settings": workspace,
        });
        std::fs::write(&file, text.to_string()).unwrap();
        let workspace = Workspace::open_file(&file).unwrap();
        let boot = Boot::for_test(workspace, &dir.path().join("user"));
        let (window, shell) =
            crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        Opened { window, shell, dir }
    }

    pub(crate) fn open_page(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-general");
        assert!(present(cx, o.window, "general-page"));
    }

    fn scroll_page(cx: &mut TestAppContext, o: &Opened, y: f32) {
        let delta =
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(y)));
        with(cx, o.window, |w, cx| w.scroll("general-page", delta, cx));
    }

    fn user_file(o: &Opened) -> PathBuf {
        o.dir.path().join("user").join("settings.json")
    }

    fn proj_file(o: &Opened) -> PathBuf {
        canonical(o, "proj").join(".coris/settings.json")
    }

    fn canonical(o: &Opened, name: &str) -> PathBuf {
        std::fs::canonicalize(o.dir.path().join(name)).unwrap()
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    /// Whether Files lists `target` in `proj` and in `other`; Settings
    /// hides the sidebar, so it is closed and opened again around the look.
    pub(crate) fn files_show_target(cx: &mut TestAppContext, o: &Opened) -> (bool, bool) {
        cx.update(|cx| o.shell.update(cx, |s, cx| s.close_settings(cx)));
        assert!(
            present(cx, o.window, "files-row-proj-src"),
            "Files is shown"
        );
        let shown = (
            present(cx, o.window, "files-row-proj-target"),
            present(cx, o.window, "files-row-other-target"),
        );
        click(cx, o.window, "title-settings");
        shown
    }

    fn scope(cx: &mut TestAppContext, o: &Opened) -> GeneralScope {
        cx.update(|cx| o.shell.read(cx).general.scope.clone())
    }

    #[gpui_kit::test]
    fn the_page_has_its_sections_and_each_control_writes_its_key(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        open_page(cx, &o);
        for id in [
            "startup",
            "files",
            "notifications",
            "chat",
            "sessions",
            "updates",
        ] {
            assert!(
                present(cx, o.window, &format!("general-section-{id}")),
                "{id}"
            );
        }
        let x = |cx: &mut TestAppContext, id: &str| {
            let id = id.to_owned();
            with(cx, o.window, move |w, _| w.find(id).bounds().origin.x)
        };
        assert!(x(cx, "general-section-startup") < x(cx, "general-section-sessions"));
        let height = with(cx, o.window, |w, _| {
            w.find("general-row-start").bounds().size.height
        });
        assert_eq!(height, px(theme::GENERAL_ROW_HEIGHT));
        let switch = with(cx, o.window, |w, _| {
            w.find("general-switch-restore").bounds().size
        });
        assert_eq!(
            (switch.width, switch.height),
            (
                px(theme::GENERAL_SWITCH_WIDTH),
                px(theme::GENERAL_SWITCH_HEIGHT)
            )
        );

        assert_eq!(
            label(cx, o.window, "general-row-start"),
            "Shows recent workspaces"
        );
        click(cx, o.window, "general-start-0");
        assert_eq!(
            label(cx, o.window, "general-row-start"),
            "Opens your last workspace"
        );
        assert!(read(&user_file(&o)).contains("\"last\""));

        assert_eq!(
            label(cx, o.window, "general-row-save"),
            format!("Saved when you press {}", save_keys())
        );
        click(cx, o.window, "general-save-1");
        assert_eq!(
            label(cx, o.window, "general-row-save"),
            "Saved 1 s after you stop typing"
        );
        click(cx, o.window, "general-save-2");
        assert_eq!(
            label(cx, o.window, "general-row-save"),
            "Saved when the tab loses focus"
        );
        assert!(read(&user_file(&o)).contains("\"on_focus_change\""));

        for (id, key) in [
            ("restore", "restore_sessions"),
            ("search-ignore", "use_ignore_files"),
            ("confirm", "confirm_close_unsaved"),
            ("preview", "markdown_preview"),
        ] {
            let switch = format!("general-switch-{id}");
            assert_eq!(label(cx, o.window, &switch), "On", "{id}");
            click(cx, o.window, &switch);
            assert_eq!(label(cx, o.window, &switch), "Off", "{id}");
            assert!(
                read(&user_file(&o)).contains(&format!("\"{key}\": false")),
                "{id}"
            );
        }
        // `059` US4.1: on by default, under NOTIFICATIONS, and saved at once.
        let below = |cx: &mut TestAppContext, a: &str, b: &str| {
            let (a, b) = (a.to_owned(), b.to_owned());
            with(cx, o.window, move |w, _| {
                w.find(a).bounds().bottom() <= w.find(b).bounds().top()
            })
        };
        assert!(below(
            cx,
            "general-section-notifications",
            "general-section-chat"
        ));
        assert_eq!(
            label(cx, o.window, "general-row-suggest-next"),
            "One small extra request after each turn"
        );
        scroll_page(cx, &o, -2000.);
        assert_eq!(label(cx, o.window, "general-switch-suggest-next"), "On");
        click(cx, o.window, "general-switch-suggest-next");
        assert_eq!(label(cx, o.window, "general-switch-suggest-next"), "Off");
        assert!(read(&user_file(&o)).contains("\"suggest_next\": false"));
        click(cx, o.window, "general-pull-request-chip");
        click(cx, o.window, "general-pull-request-never");
        assert!(read(&user_file(&o)).contains("\"pull_request\": \"never\""));
        scroll_page(cx, &o, 2000.);
        // Ignored files are dimmed at first; word wrap starts off.
        assert_eq!(label(cx, o.window, "general-switch-ignore"), "Off");
        click(cx, o.window, "general-switch-ignore");
        assert!(read(&user_file(&o)).contains("\"hide_ignored\": true"));
        assert_eq!(label(cx, o.window, "general-switch-format"), "Off");
        click(cx, o.window, "general-switch-format");
        assert_eq!(label(cx, o.window, "general-switch-format"), "On");
        assert_eq!(label(cx, o.window, "general-switch-wrap"), "Off");
        click(cx, o.window, "general-switch-wrap");
        assert_eq!(label(cx, o.window, "general-switch-wrap"), "On");
        assert!(read(&user_file(&o)).contains("\"word_wrap\": true"));
        assert_eq!(
            label(cx, o.window, "status-saved"),
            format!("Saved to {}", short_path(&user_file(&o)))
        );
    }

    #[gpui_kit::test]
    fn the_font_size_steppers_write_their_keys(cx: &mut TestAppContext) {
        let o = open_two(cx, r#"{ "chat": { "font_size": 32 } }"#, json!({}), "");
        open_page(cx, &o);
        assert!(present(cx, o.window, "general-section-fonts"));
        let resolved = |cx: &mut TestAppContext, scope: Scope<'_>| {
            let s = cx.update(|cx| o.shell.read(cx).settings.resolve_at(scope));
            [s.editor.font_size, s.terminal.font_size, s.chat.font_size].map(FontSize::px)
        };
        for (id, value) in [
            ("editor-font", "13"),
            ("terminal-font", "13"),
            ("chat-font", "32"),
        ] {
            assert_eq!(label(cx, o.window, &format!("general-{id}")), value, "{id}");
        }
        click(cx, o.window, "general-editor-font-increase");
        click(cx, o.window, "general-terminal-font-decrease");
        // At the largest size, + does nothing.
        click(cx, o.window, "general-chat-font-increase");
        assert_eq!(resolved(cx, Scope::User), [14, 12, 32]);
        assert_eq!(label(cx, o.window, "general-editor-font"), "14");
        assert!(read(&user_file(&o)).contains("\"font_size\": 14"));
        click(cx, o.window, "general-chat-font-decrease");
        assert_eq!(resolved(cx, Scope::User), [14, 12, 31]);

        // A folder sets the editor's size but not the terminal's.
        click(cx, o.window, "general-scope-folder-0");
        let proj = canonical(&o, "proj");
        click(cx, o.window, "general-editor-font-increase");
        click(cx, o.window, "general-terminal-font-increase");
        assert_eq!(resolved(cx, Scope::Project(&proj)), [15, 12, 31]);
        let text = read(&proj_file(&o));
        assert!(text.contains("\"font_size\": 15"), "{text}");
        assert!(!text.contains("terminal"), "{text}");
        assert!(present(cx, o.window, "general-dot-editor-font"));
    }

    /// `016` US3.8: a text size follows Appearance until it is set here.
    #[gpui_kit::test]
    fn a_text_size_follows_appearance_until_it_is_set(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        let sizes = |cx: &mut TestAppContext| {
            ["editor-font", "terminal-font", "chat-font"]
                .map(|id| label(cx, o.window, &format!("general-{id}")))
        };
        let appearance = |cx: &mut TestAppContext, key: &str, px: u16| {
            crate::edit_commands::tests::act(cx, &o, |s, _, cx| {
                s.settings.write(Scope::User, key, px.into()).unwrap();
                s.apply_settings_change(cx);
            })
        };
        for id in ["editor-font", "terminal-font", "chat-font"] {
            let from = format!("general-from-{id}");
            assert_eq!(label(cx, o.window, &from), "From Appearance");
            assert!(!present(cx, o.window, &format!("general-dot-{id}")));
            assert!(!present(cx, o.window, &format!("general-reset-{id}")));
        }
        assert!(
            !present(cx, o.window, "general-from-wrap"),
            "other settings are the user's own here"
        );
        click(cx, o.window, "general-editor-font-increase");
        assert_eq!(sizes(cx), ["14", "13", "14"]);
        assert!(!present(cx, o.window, "general-from-editor-font"));
        assert!(present(cx, o.window, "general-dot-editor-font"));
        appearance(cx, "appearance.code_font_size", 16);
        appearance(cx, "appearance.interface_font_size", 15);
        assert_eq!(sizes(cx), ["14", "16", "16"], "the one set here stays");

        click(cx, o.window, "general-scope-folder-0");
        let from =
            |cx: &mut TestAppContext, id: &str| label(cx, o.window, &format!("general-from-{id}"));
        assert_eq!(from(cx, "editor-font"), "From User");
        assert_eq!(from(cx, "chat-font"), "From Appearance");
        click(cx, o.window, "general-scope-user");

        click(cx, o.window, "general-reset-editor-font");
        assert_eq!(sizes(cx), ["16", "16", "16"]);
        assert_eq!(from(cx, "editor-font"), "From Appearance");
        assert!(!present(cx, o.window, "general-dot-editor-font"));
        assert!(!read(&user_file(&o)).contains("\"editor\": {\n    \"font_size\""));
        appearance(cx, "appearance.code_font_size", 12);
        assert_eq!(sizes(cx), ["12", "12", "16"]);
    }

    #[gpui_kit::test]
    fn a_folder_override_shows_a_dot_and_reset_removes_it(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-0");
        assert_eq!(scope(cx, &o), GeneralScope::Folder(canonical(&o, "proj")));
        assert_eq!(
            label(cx, o.window, "general-scope-note"),
            "Showing what applies to proj. A dot marks a setting changed here."
        );
        assert_eq!(label(cx, o.window, "general-from-ignore"), "From User");
        assert!(!present(cx, o.window, "general-dot-ignore"));

        click(cx, o.window, "general-switch-ignore");
        assert!(read(&proj_file(&o)).contains("\"hide_ignored\": true"));
        assert!(present(cx, o.window, "general-dot-ignore"));
        assert!(present(cx, o.window, "general-reset-ignore"));
        assert!(!present(cx, o.window, "general-from-ignore"));
        assert_eq!(
            label(cx, o.window, "status-saved"),
            format!("Saved to {}", short_path(&proj_file(&o)))
        );
        // Files follows at once, for that folder only.
        assert_eq!(files_show_target(cx, &o), (false, true));

        click(cx, o.window, "general-reset-ignore");
        assert!(!read(&proj_file(&o)).contains("hide_ignored"));
        assert_eq!(label(cx, o.window, "general-from-ignore"), "From User");
        assert!(!present(cx, o.window, "general-dot-ignore"));
        assert_eq!(files_show_target(cx, &o), (true, true));
    }

    #[gpui_kit::test]
    fn a_workspace_value_reads_from_workspace_in_a_folder(cx: &mut TestAppContext) {
        let o = open_two(
            cx,
            "",
            json!({ "editor": { "auto_save": "after_delay" } }),
            "",
        );
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-1");
        assert_eq!(label(cx, o.window, "general-from-save"), "From Workspace");
        assert_eq!(
            label(cx, o.window, "general-row-save"),
            "Saved 1 s after you stop typing"
        );
        click(cx, o.window, "general-scope-workspace");
        assert_eq!(
            label(cx, o.window, "general-scope-note"),
            "Showing what applies to this workspace. A dot marks a setting changed here."
        );
        assert!(present(cx, o.window, "general-dot-save"));
        click(cx, o.window, "general-scope-user");
        assert!(!present(cx, o.window, "general-dot-save"));
        assert!(!present(cx, o.window, "general-from-save"));
        assert_eq!(
            label(cx, o.window, "general-row-save"),
            format!("Saved when you press {}", save_keys())
        );
    }

    #[gpui_kit::test]
    fn user_only_sections_lock_at_a_wider_scope(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert!(!present(cx, o.window, "general-lock-startup"));
        click(cx, o.window, "general-scope-workspace");
        for id in [
            "startup",
            "notifications",
            "chat",
            "updates",
            "command-line",
        ] {
            assert!(present(cx, o.window, &format!("general-lock-{id}")), "{id}");
        }
        assert!(!present(cx, o.window, "general-lock-files"));
        assert!(!present(cx, o.window, "general-lock-sessions"));
        // A locked switch does nothing.
        click(cx, o.window, "general-switch-restore");
        assert_eq!(label(cx, o.window, "general-switch-restore"), "On");
        assert!(!read(&user_file(&o)).contains("restore_sessions"));
        click(cx, o.window, "general-change-in-user-startup");
        assert_eq!(scope(cx, &o), GeneralScope::User);
        assert!(!present(cx, o.window, "general-lock-startup"));
        assert_eq!(
            label(cx, o.window, "general-scope-note"),
            "Your defaults. A workspace or folder can override the settings that are not \
             marked “user only”."
        );
    }

    /// `058` User Story 3.
    #[cfg(unix)]
    #[gpui_kit::test]
    fn the_command_row_says_what_coris_starts(cx: &mut TestAppContext) {
        use crate::command_link::tests::{computer, point};
        use crate::settings_view::tests::bounds;
        use coris_workspace::updates::{Os, PACKAGE_MARKER};
        let o = open_two(cx, "", json!({}), "");
        let probe = computer(&o, Os::Linux);
        cx.update(|cx| crate::command_link::set_probe(probe.clone(), cx));
        // Read again each time the page is shown (US3.5).
        let row = |cx: &mut TestAppContext| {
            open_page(cx, &o);
            cx.run_until_parked();
            let button = present(cx, o.window, "general-command-button")
                .then(|| label(cx, o.window, "general-command-button"));
            (label(cx, o.window, "general-row-command"), button)
        };
        let place = short_path(&probe.place);
        let install = Some("Install".to_owned());
        assert_eq!(
            row(cx),
            (
                "Open folders from a terminal with coris .".into(),
                install.clone()
            )
        );
        let updates = bounds(cx, o.window, "general-section-updates");
        let command = bounds(cx, o.window, "general-section-command-line");
        assert!(command.top() > updates.bottom());

        let other = o.dir.path().join("other.app/coris.app/bin/coris");
        point(&probe, &other);
        let app = short_path(&o.dir.path().join("other.app/coris.app"));
        let hint = format!("Points to a copy that is gone \u{b7} {app}");
        assert_eq!(row(cx), (hint, install.clone()));

        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        std::fs::write(&other, "").unwrap();
        let app = short_path(
            &o.dir
                .path()
                .canonicalize()
                .unwrap()
                .join("other.app/coris.app"),
        );
        let hint = format!("Points to another copy \u{b7} {app}");
        assert_eq!(row(cx), (hint, install.clone()));

        std::fs::remove_file(&probe.place).unwrap();
        std::fs::write(&probe.place, "").unwrap();
        assert_eq!(row(cx), (format!("Something else is at {place}"), install));

        point(&probe, &probe.exe);
        let uninstall = Some("Uninstall".to_owned());
        assert_eq!(row(cx), (format!("Installed at {place}"), uninstall));
        assert_eq!(label(cx, o.window, "general-command-state"), "Installed");
        // Locked at a wider scope.
        click(cx, o.window, "general-scope-workspace");
        scroll_page(cx, &o, -2000.);
        click(cx, o.window, "general-command-button");
        cx.run_until_parked();
        scroll_page(cx, &o, 2000.);
        assert!(probe.place.exists());
        click(cx, o.window, "general-scope-user");
        scroll_page(cx, &o, -2000.);
        click(cx, o.window, "general-command-button");
        cx.run_until_parked();
        assert!(!probe.place.exists());
        assert_eq!(label(cx, o.window, "general-command-button"), "Install");

        std::fs::write(probe.exe.with_file_name(PACKAGE_MARKER), "").unwrap();
        let hint = format!(
            "Installed by the installer \u{b7} {}",
            short_path(&probe.exe)
        );
        assert_eq!(row(cx), (hint, None));
    }

    #[gpui_kit::test]
    fn the_workspace_chip_is_disabled_without_a_workspace_file(cx: &mut TestAppContext) {
        let o = open_proj(cx, |_| {});
        open_page(cx, &o);
        click(cx, o.window, "general-scope-workspace");
        assert_eq!(scope(cx, &o), GeneralScope::User);
        click(cx, o.window, "general-scope-folder-0");
        assert_eq!(scope(cx, &o), GeneralScope::Folder(o.proj()));
    }

    #[gpui_kit::test]
    fn a_file_that_does_not_parse_is_shown_and_not_overwritten(cx: &mut TestAppContext) {
        let o = open_two(cx, "{ \"files\": ", json!({}), "");
        open_page(cx, &o);
        let error = label(cx, o.window, "general-error");
        assert!(error.contains("settings.json:"), "{error}");
        click(cx, o.window, "general-switch-ignore");
        assert_eq!(read(&user_file(&o)), "{ \"files\": ");
        // A folder's own file has no error.
        click(cx, o.window, "general-scope-folder-0");
        assert!(!present(cx, o.window, "general-error"));
    }

    #[gpui_kit::test]
    fn removing_the_selected_folder_returns_to_user(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-1");
        let id = cx.update(|cx| o.shell.read(cx).workspace.projects[1].id);
        with(cx, o.window, |w, cx| {
            o.shell.update(cx, |s, cx| s.remove_folder(id, w, cx))
        });
        assert_eq!(scope(cx, &o), GeneralScope::User);
    }

    fn field_state(cx: &mut TestAppContext, o: &Opened, prefix: bool) -> Entity<InputState> {
        cx.update(|cx| {
            let general = &o.shell.read(cx).general;
            if prefix {
                general.prefix.clone()
            } else {
                general.location.clone()
            }
            .unwrap()
        })
    }

    /// Focuses a field, replaces its text and presses `key` ("enter"), or
    /// blurs it when `key` is empty.
    fn type_field(cx: &mut TestAppContext, o: &Opened, prefix: bool, text: &str, key: &str) {
        let state = field_state(cx, o, prefix);
        let (text, key) = (text.to_owned(), key.to_owned());
        let field = state.clone();
        with(cx, o.window, move |w, cx| {
            let handle = field.read(cx).focus_handle(cx);
            w.focus(&handle, cx);
            field.update(cx, |s, cx| s.set_value(text, w, cx));
        });
        cx.run_until_parked();
        if key.is_empty() {
            // The headless window does not move focus by itself; the widget
            // reports a focus that moved away as `Blur` (as in `editor`).
            cx.update(|cx| state.update(cx, |_, cx| cx.emit(InputEvent::Blur)));
        } else {
            with(cx, o.window, move |w, cx| w.press(&key, cx));
        }
        cx.run_until_parked();
    }

    fn sessions(cx: &mut TestAppContext, o: &Opened) -> coris_settings::SessionSettings {
        cx.update(|cx| o.shell.read(cx).settings.resolve_at(Scope::User).sessions)
    }

    #[gpui_kit::test]
    fn run_in_and_remove_after_merge_write_their_keys(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert_eq!(
            label(cx, o.window, "general-row-run"),
            "On its own branch and directory"
        );
        click(cx, o.window, "general-run-1");
        assert_eq!(
            label(cx, o.window, "general-row-run"),
            "Directly in your working tree"
        );
        assert!(read(&user_file(&o)).contains("\"run_in\": \"folder\""));
        assert_eq!(label(cx, o.window, "general-switch-clean"), "On");
        click(cx, o.window, "general-switch-clean");
        assert!(!sessions(cx, &o).remove_after_merge);
        // A folder value is marked and resets.
        click(cx, o.window, "general-scope-folder-0");
        click(cx, o.window, "general-run-0");
        assert!(read(&proj_file(&o)).contains("\"run_in\": \"worktree\""));
        assert!(present(cx, o.window, "general-dot-run"));
        click(cx, o.window, "general-reset-run");
        assert!(!present(cx, o.window, "general-dot-run"));
        assert_eq!(
            label(cx, o.window, "general-row-run"),
            "Directly in your working tree"
        );
    }

    #[gpui_kit::test]
    fn the_fields_write_on_enter_and_on_blur(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        let field = with(cx, o.window, |w, _| {
            w.find("general-field-prefix").bounds().size
        });
        assert_eq!(
            (field.width, field.height),
            (px(theme::GENERAL_FIELD_WIDTH), px(theme::FIELD_HEIGHT))
        );
        cx.update(|cx| {
            let prefix = field_state_value(&o, cx, true);
            assert_eq!(prefix, "agent/");
        });
        type_field(cx, &o, true, "shop/", "enter");
        assert_eq!(sessions(cx, &o).branch_prefix, "shop/");
        type_field(cx, &o, false, "~/trees", "");
        assert_eq!(sessions(cx, &o).worktree_location, "~/trees");
        type_field(cx, &o, true, "", "enter");
        assert_eq!(sessions(cx, &o).branch_prefix, "");
        assert!(read(&user_file(&o)).contains("\"branch_prefix\": \"\""));
        // Another scope shows its own value.
        click(cx, o.window, "general-scope-folder-0");
        type_field(cx, &o, true, "proj/", "enter");
        assert!(read(&proj_file(&o)).contains("\"branch_prefix\": \"proj/\""));
        click(cx, o.window, "general-scope-user");
        cx.update(|cx| assert_eq!(field_state_value(&o, cx, true), ""));
    }

    fn field_state_value(o: &Opened, cx: &gpui_kit::App, prefix: bool) -> String {
        let general = &o.shell.read(cx).general;
        let state = if prefix {
            &general.prefix
        } else {
            &general.location
        };
        state.as_ref().unwrap().read(cx).value().to_string()
    }

    #[gpui_kit::test]
    fn the_default_agent_menu_lists_the_registry_and_writes_the_choice(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "general-agent"), "Claude Code");
        assert!(!present(cx, o.window, "general-agent-menu"));
        click(cx, o.window, "general-agent");
        assert!(present(cx, o.window, "general-agent-menu"));
        assert!(present(cx, o.window, "general-agent-claude-code"));
        assert!(present(cx, o.window, "general-agent-codex"));
        click(cx, o.window, "general-agent-codex");
        assert!(!present(cx, o.window, "general-agent-menu"));
        assert_eq!(sessions(cx, &o).default_agent, "codex");
        assert_eq!(label(cx, o.window, "general-agent"), "Codex");
        // New session takes it as its default.
        let agent = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .settings
                .resolve(Some(&shell.workspace.projects[0].root))
                .sessions
                .default_agent
        });
        assert_eq!(agent, "codex");
        // An id the registry does not know is shown as written.
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.settings
                    .write(Scope::User, "sessions.default_agent", json!("my-agent"))
                    .unwrap();
                cx.notify();
            })
        });
        assert_eq!(label(cx, o.window, "general-agent"), "my-agent");
    }

    /// Replaces the release source with `reply`, counting the calls.
    fn stub_releases(
        cx: &mut TestAppContext,
        reply: Result<String, String>,
    ) -> Arc<std::sync::atomic::AtomicUsize> {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = calls.clone();
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.source = Arc::new(move || {
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    reply.clone()
                });
            })
        });
        calls
    }

    fn release(tag: &str, pre: bool) -> serde_json::Value {
        json!({
            "tag_name": tag,
            "draft": false,
            "prerelease": pre,
            "html_url": format!("https://example.test/{tag}"),
        })
    }

    fn calls(counter: &std::sync::atomic::AtomicUsize) -> usize {
        counter.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn update_hint(cx: &mut TestAppContext, o: &Opened) -> String {
        label(cx, o.window, "general-row-channel")
    }

    #[gpui_kit::test]
    fn check_now_shows_a_newer_release_with_its_link(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        let reply = json!([release("v99.0.0", false), release("v0.0.1", false)]).to_string();
        let counter = stub_releases(cx, Ok(reply));
        open_page(cx, &o);
        assert_eq!(
            update_hint(cx, &o),
            format!("Coris {}", env!("CARGO_PKG_VERSION"))
        );
        // Nothing asks by itself: not opening, not a scope, not a write.
        click(cx, o.window, "general-scope-folder-0");
        click(cx, o.window, "general-switch-ignore");
        click(cx, o.window, "general-scope-user");
        assert_eq!(calls(&counter), 0);

        click(cx, o.window, "general-check-now");
        assert_eq!(calls(&counter), 1);
        assert_eq!(update_hint(cx, &o), "Coris 99.0.0 is available");
        assert_eq!(
            label(cx, o.window, "general-release-link"),
            "https://example.test/v99.0.0"
        );
    }

    #[gpui_kit::test]
    fn check_now_says_up_to_date_or_why_it_could_not_check(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        stub_releases(cx, Ok(json!([release("v0.0.1", false)]).to_string()));
        open_page(cx, &o);
        click(cx, o.window, "general-check-now");
        assert_eq!(update_hint(cx, &o), "Up to date");
        assert!(!present(cx, o.window, "general-release-link"));
        stub_releases(cx, Err("no network".into()));
        click(cx, o.window, "general-check-now");
        assert_eq!(update_hint(cx, &o), "Could not check: no network");
        stub_releases(cx, Ok("<html>".into()));
        click(cx, o.window, "general-check-now");
        assert!(update_hint(cx, &o).starts_with("Could not check: the reply could not be read"));
    }

    #[gpui_kit::test]
    fn preview_counts_a_pre_release_that_stable_ignores(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        stub_releases(cx, Ok(json!([release("v99.0.0-beta.1", true)]).to_string()));
        open_page(cx, &o);
        click(cx, o.window, "general-check-now");
        // Stable counts pre-releases while Coris runs one (`045` R13).
        let running_a_pre_release = crate::update_model::CURRENT.contains('-');
        assert_eq!(
            update_hint(cx, &o),
            if running_a_pre_release {
                "Coris 99.0.0-beta.1 is available"
            } else {
                "Up to date"
            }
        );
        click(cx, o.window, "general-channel-1");
        assert!(read(&user_file(&o)).contains("\"channel\": \"preview\""));
        click(cx, o.window, "general-check-now");
        assert_eq!(update_hint(cx, &o), "Coris 99.0.0-beta.1 is available");
    }

    fn model_state(cx: &mut TestAppContext) -> UpdateState {
        cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).state.clone())
    }

    fn update_release() -> String {
        json!([crate::update_model::tests::release("v99.0.0")]).to_string()
    }

    #[gpui_kit::test]
    fn the_check_automatically_switch_gates_every_check_but_check_now(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        let fakes = crate::update_model::tests::fake(cx, Ok(update_release()));
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "general-switch-auto-update"), "On");
        click(cx, o.window, "general-switch-auto-update");
        assert!(read(&user_file(&o)).contains("\"auto_check\": false"));
        assert_eq!(label(cx, o.window, "general-switch-auto-update"), "Off");
        crate::update_model::tests::start_timer(cx);
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(13 * 60 * 60));
        cx.run_until_parked();
        assert_eq!(calls(&fakes.checks), 0, "no request on its own (SC-004)");
        click(cx, o.window, "general-check-now");
        assert_eq!(calls(&fakes.checks), 1);
    }

    #[gpui_kit::test]
    fn with_the_switch_off_check_now_offers_a_download(cx: &mut TestAppContext) {
        let o = open_two(
            cx,
            r#"{ "updates": { "auto_check": false } }"#,
            json!({}),
            "",
        );
        let fakes = crate::update_model::tests::fake(cx, Ok(update_release()));
        open_page(cx, &o);
        click(cx, o.window, "general-check-now");
        assert!(present(cx, o.window, "general-update-download"));
        assert!(present(cx, o.window, "general-update-skip"));
        assert_eq!(calls(&fakes.downloads), 0, "nothing downloads by itself");
        click(cx, o.window, "general-update-download");
        cx.run_until_parked();
        assert_eq!(calls(&fakes.downloads), 1);
    }

    #[gpui_kit::test]
    fn a_newer_version_waits_for_update_in_the_title_bar(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        let fakes = crate::update_model::tests::fake(cx, Ok(update_release()));
        open_page(cx, &o);
        assert!(!present(cx, o.window, "title-update"));
        click(cx, o.window, "general-check-now");
        cx.run_until_parked();
        assert_eq!(calls(&fakes.downloads), 0, "nothing downloads by itself");
        assert_eq!(label(cx, o.window, "title-update"), "Update");
        click(cx, o.window, "title-update");
        cx.run_until_parked();
        assert_eq!(calls(&fakes.downloads), 1);
        // The fake download fails: the banner says why, the button goes.
        assert!(present(cx, o.window, "banner-update-failed"));
        assert!(!present(cx, o.window, "title-update"));
    }

    #[gpui_kit::test]
    fn an_announced_version_links_its_release_notes_and_writes_nothing(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        let fakes = crate::update_model::tests::fake(cx, Ok(update_release()));
        cx.update(|cx| {
            UpdateModel::global(cx).unwrap().update(cx, |m, _| {
                m.kind = coris_workspace::updates::InstallKind::Announce(
                    coris_workspace::updates::AnnounceReason::PackageManaged,
                )
            })
        });
        open_page(cx, &o);
        click(cx, o.window, "general-check-now");
        cx.run_until_parked();
        assert!(present(cx, o.window, "banner-update-available"));
        assert!(!present(cx, o.window, "general-update-download"));
        click(cx, o.window, "banner-update-available-action");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.test/v99.0.0")
        );
        click(cx, o.window, "general-update-notes");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.test/v99.0.0")
        );
        assert_eq!(calls(&fakes.downloads), 0);
        let dir = cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).dir.clone());
        assert!(!dir.downloads().exists() && !dir.ready().exists());
    }

    #[gpui_kit::test]
    fn skip_this_version_hides_a_ready_update_and_deletes_it(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        let started = crate::update_model::tests::ready_to_install(cx, o.dir.path());
        open_page(cx, &o);
        assert!(present(cx, o.window, "title-update"));
        assert!(present(cx, o.window, "general-update-restart"));
        let ready = cx.update(|cx| UpdateModel::global(cx).unwrap().read(cx).dir.ready());
        assert!(ready.exists());
        click(cx, o.window, "general-update-skip");
        assert_eq!(model_state(cx), UpdateState::Idle);
        assert!(!ready.exists());
        assert!(!present(cx, o.window, "title-update"));
        assert!(!present(cx, o.window, "general-update-skip"));
        assert!(started.lock().unwrap().is_empty());
    }

    #[gpui_kit::test]
    fn notifications_and_updates_write_and_lock(cx: &mut TestAppContext) {
        let o = open_two(cx, "", json!({}), "");
        open_page(cx, &o);
        for row in ["needs-you", "finished", "failed"] {
            assert_eq!(
                label(cx, o.window, &format!("general-{row}-chip")),
                "When Coris is in the background",
                "{row}"
            );
        }
        // The rows are below the fold: the page scrolls to them and back.
        scroll_page(cx, &o, -260.);
        click(cx, o.window, "general-failed-chip");
        assert!(present(cx, o.window, "general-failed-menu"));
        click(cx, o.window, "general-failed-always");
        assert!(!present(cx, o.window, "general-failed-menu"));
        assert!(read(&user_file(&o)).contains("\"failed\": \"always\""));
        assert_eq!(label(cx, o.window, "general-failed-chip"), "Always");
        assert_eq!(label(cx, o.window, "general-switch-sound"), "Off");
        click(cx, o.window, "general-switch-sound");
        assert!(read(&user_file(&o)).contains("\"sound\": true"));
        for gone in ["usage", "crash", "auto"] {
            assert!(
                !present(cx, o.window, &format!("general-row-{gone}")),
                "{gone}"
            );
        }
        scroll_page(cx, &o, 260.);
        click(cx, o.window, "general-scope-folder-0");
        assert!(present(cx, o.window, "general-lock-notifications"));
        assert!(present(cx, o.window, "general-lock-updates"));
    }

    mod effects {
        use std::cell::RefCell;

        use coris_agent::testing::{Script, Step};

        use super::*;
        use crate::agent_sessions::window_tests::{
            agents, forget_sessions, git, open_with, repo, start, state, type_task, wait_idle,
            wait_until,
        };

        fn record(cx: &mut TestAppContext, o: &Opened) -> Rc<RefCell<Vec<Notice>>> {
            let sent = Rc::new(RefCell::new(Vec::new()));
            let log = sent.clone();
            cx.update(|cx| {
                o.shell.update(cx, |s, _| {
                    s.general.notifier = Rc::new(move |n| log.borrow_mut().push(n));
                })
            });
            sent
        }

        fn prompt(cx: &mut TestAppContext, o: &Opened, id: &SessionId, text: &str) {
            let agents = agents(cx, o);
            let (id, text) = (id.clone(), text.to_owned());
            cx.update(|cx| agents.update(cx, |a, cx| a.send(&id, text, cx)).unwrap());
        }

        fn set_active(cx: &mut TestAppContext, o: &Opened, active: bool) {
            if active {
                with(cx, o.window, |w, _| w.activate_window());
                cx.run_until_parked();
            } else {
                gpui_kit::VisualTestContext::from_window(o.window.into(), cx).deactivate_window();
            }
        }

        /// 040 US4.11: a question notifies with its count and its headers,
        /// with no "Allow once".
        #[gpui_kit::test]
        fn a_question_notifies_with_its_headers(cx: &mut TestAppContext) {
            let script = Script::new()
                .on_prompt("Add refund endpoint", vec![Step::say("m1", &["Done."])])
                .on_prompt(
                    "ask",
                    vec![
                        Step::ask("q1", &[("Scope", &["A", "B"]), ("Tests", &["C", "D"])]),
                        Step::WaitCancel,
                    ],
                );
            let o = open_with(
                cx,
                script,
                r#""notifications": { "needs_you": "always" }"#,
                |_| {},
            );
            let sent = record(cx, &o);
            set_active(cx, &o, true);
            let id = start(cx, &o, "Add refund endpoint");
            wait_idle(cx, &o, &id);
            prompt(cx, &o, &id, "ask");
            wait_until(cx, "the question", |_| !sent.borrow().is_empty());
            let notice = sent.borrow()[0].clone();
            assert_eq!(notice.title, "Fake has 2 questions");
            assert_eq!(notice.body, "Add refund endpoint \u{b7} Scope, Tests");
            assert!(notice.allow_once.is_none());
        }

        /// US5.2, US5.5: "Always" notifies even with Coris in front, with
        /// the session's title and one line of what it wants; the default
        /// (in the background) does not.
        #[gpui_kit::test]
        fn a_request_notifies_with_the_title_and_what_it_wants(cx: &mut TestAppContext) {
            let script = Script::new()
                .on_prompt("Add refund endpoint", vec![Step::say("m1", &["Done."])])
                .on_prompt(
                    "ask",
                    vec![
                        Step::ask_command("t1", "cargo test -p api refund\nsecond line"),
                        Step::WaitCancel,
                    ],
                );
            let o = open_with(
                cx,
                script,
                r#""notifications": { "needs_you": "always" }"#,
                |_| {},
            );
            let sent = record(cx, &o);
            set_active(cx, &o, true);
            let id = start(cx, &o, "Add refund endpoint");
            wait_idle(cx, &o, &id);
            assert!(sent.borrow().is_empty(), "a finished turn, in front");
            prompt(cx, &o, &id, "ask");
            wait_until(cx, "the request", |_| !sent.borrow().is_empty());
            let notice = sent.borrow()[0].clone();
            assert_eq!(notice.title, "Fake needs your approval");
            assert_eq!(
                notice.body,
                "Add refund endpoint \u{b7} wants to run cargo test -p api refund"
            );
            assert_eq!(notice.session, id);
            assert!(notice.allow_once.is_some());
            assert!(!notice.sound);
        }

        /// US5.4, FR-013: Allow once answers only its own pending request,
        /// once; Open selects the session.
        #[gpui_kit::test]
        fn allow_once_answers_the_pending_request_once_and_open_selects(cx: &mut TestAppContext) {
            let script = Script::new()
                .on_prompt("ask", vec![Step::ask_command("t1", "ls"), Step::WaitCancel])
                .on_prompt("*", vec![Step::say("m1", &["Done."])]);
            let log = script.clone();
            let o = open_with(
                cx,
                script,
                r#""notifications": { "needs_you": "always" }"#,
                |_| {},
            );
            let sent = record(cx, &o);
            let id = start(cx, &o, "ask");
            wait_until(cx, "the notice", |_| !sent.borrow().is_empty());
            let request = sent.borrow()[0].allow_once.expect("allow once offered");
            let other = start(cx, &o, "");
            wait_idle(cx, &o, &other);

            let act = |cx: &mut TestAppContext, action: NoticeAction| {
                let shell = o.shell.clone();
                with(cx, o.window, move |w, cx| {
                    shell.update(cx, |s, cx| s.notice_action(action, w, cx))
                });
                cx.run_until_parked();
            };
            act(cx, NoticeAction::AllowOnce(id.clone(), request));
            wait_until(cx, "the answer", |_| {
                log.calls().iter().any(|c| c == "permission:AllowOnce")
            });
            assert_eq!(
                {
                    let a = agents(cx, &o);
                    cx.update(|cx| a.read(cx).selected_id().cloned())
                },
                Some(other.clone()),
                "Allow once leaves Coris where it is"
            );
            act(cx, NoticeAction::AllowOnce(id.clone(), request));
            let answers = log
                .calls()
                .into_iter()
                .filter(|c| c.starts_with("permission:"))
                .count();
            assert_eq!(answers, 1, "a decided request is not answered again");

            act(cx, NoticeAction::Open(id.clone()));
            assert_eq!(
                {
                    let a = agents(cx, &o);
                    cx.update(|cx| a.read(cx).selected_id().cloned())
                },
                Some(id)
            );
        }

        #[gpui_kit::test]
        fn a_turn_that_ends_in_the_background_notifies_unless_never(cx: &mut TestAppContext) {
            let script = Script::new().on_prompt("*", vec![Step::say("m1", &["Done."])]);
            let o = open_with(cx, script, r#""notifications": { "sound": true }"#, |_| {});
            let sent = record(cx, &o);
            set_active(cx, &o, true);
            let id = start(cx, &o, "work");
            wait_idle(cx, &o, &id);
            assert!(sent.borrow().is_empty());
            set_active(cx, &o, false);
            prompt(cx, &o, &id, "again");
            wait_until(cx, "the turn to end", |cx| {
                state(cx, &o, &id) == SessionState::Idle && !sent.borrow().is_empty()
            });
            let a = agents(cx, &o);
            let title = cx.update(|cx| a.read(cx).session(&id).unwrap().info.title.clone());
            let notice = sent.borrow()[0].clone();
            assert_eq!(notice.title, "Fake finished a turn");
            assert_eq!(notice.body, title);
            assert!(notice.sound);
            assert_eq!(notice.allow_once, None);
        }

        #[gpui_kit::test]
        fn never_sends_nothing(cx: &mut TestAppContext) {
            let script = Script::new().on_prompt("*", vec![Step::say("m1", &["Done."])]);
            let o = open_with(
                cx,
                script,
                r#""notifications": { "finished": "never" }"#,
                |_| {},
            );
            let sent = record(cx, &o);
            let id = start(cx, &o, "work");
            wait_idle(cx, &o, &id);
            set_active(cx, &o, false);
            prompt(cx, &o, &id, "again");
            wait_idle(cx, &o, &id);
            assert!(sent.borrow().is_empty());
        }

        #[gpui_kit::test]
        fn restore_sessions_off_keeps_them_saved_but_unlisted(cx: &mut TestAppContext) {
            let script = Script::new().on_prompt("*", vec![Step::say("m1", &["Done."])]);
            let o = open_with(cx, script, "", |_| {});
            let id = start(cx, &o, "work");
            wait_idle(cx, &o, &id);
            forget_sessions(cx, &o);
            let restore = |cx: &mut TestAppContext| {
                let shell = o.shell.clone();
                with(cx, o.window, move |w, cx| {
                    shell.update(cx, |s, cx| s.restore_sessions(w, cx))
                });
                cx.run_until_parked();
            };
            cx.update(|cx| {
                o.shell.update(cx, |s, _| {
                    s.settings
                        .write(Scope::User, "startup.restore_sessions", json!(false))
                        .unwrap();
                })
            });
            restore(cx);
            let count = |cx: &mut TestAppContext| {
                let agents = agents(cx, &o);
                cx.update(|cx| agents.read(cx).sessions().len())
            };
            assert_eq!(count(cx), 0);
            cx.update(|cx| {
                o.shell.update(cx, |s, _| {
                    s.settings
                        .write(Scope::User, "startup.restore_sessions", json!(true))
                        .unwrap();
                })
            });
            restore(cx);
            assert_eq!(count(cx), 1);
            assert_eq!(state(cx, &o, &id), SessionState::Idle);
        }

        /// A repository folder with the fake agent; sessions get worktrees
        /// under a temporary folder.
        fn open_repo(cx: &mut TestAppContext, more: &str) -> (Opened, tempfile::TempDir) {
            let trees = tempfile::tempdir().unwrap();
            let trees_path = std::fs::canonicalize(trees.path()).unwrap();
            let settings = format!(
                r#""sessions": {{ "worktree_location": {}{more} }}"#,
                serde_json::Value::from(trees_path.display().to_string())
            );
            let script = Script::new().on_prompt("*", vec![Step::say("m1", &["Done."])]);
            let o = open_with(cx, script, &settings, repo);
            let proj = o.proj();
            cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, true).unwrap());
            (o, trees)
        }

        /// Starts a worktree session on `task`, commits a file on its branch
        /// and merges that branch into `main`, which moves past it.
        fn merged_session(cx: &mut TestAppContext, o: &Opened, task: &str) -> (SessionId, PathBuf) {
            click(cx, o.window, "new-session");
            crate::agent_sessions::window_tests::pick(cx, o, "draft-agent", "draft-agent-fake");
            type_task(cx, o.window, task);
            click(cx, o.window, "draft-send");
            wait_until(cx, "the draft to become a session", |cx| {
                !present(cx, o.window, "new-session-draft")
            });
            let id = crate::agent_sessions::window_tests::selected(cx, o);
            wait_idle(cx, o, &id);
            let agents = agents(cx, o);
            let (worktree, branch) =
                cx.update(
                    |cx| match &agents.read(cx).session(&id).unwrap().info.workdir {
                        coris_agent::SessionWorkdir::Worktree {
                            worktree, branch, ..
                        } => (worktree.clone(), branch.clone()),
                        other => panic!("not a worktree: {other:?}"),
                    },
                );
            let who = ["-c", "user.name=T", "-c", "user.email=t@e"];
            write(&worktree, &format!("{task}.txt"), "x\n");
            git(&worktree, &["add", "-A"]);
            git(
                &worktree,
                &[who[0], who[1], who[2], who[3], "commit", "-q", "-m", task],
            );
            let proj = o.proj();
            write(&proj, &format!("main-{task}.txt"), "m\n");
            git(&proj, &["add", "-A"]);
            git(
                &proj,
                &[who[0], who[1], who[2], who[3], "commit", "-q", "-m", "main"],
            );
            git(
                &proj,
                &[
                    who[0], who[1], who[2], who[3], "merge", "-q", "--no-ff", "-m", "merge",
                    &branch,
                ],
            );
            (id, worktree)
        }

        fn sweep(cx: &mut TestAppContext, o: &Opened) {
            let shell = o.shell.clone();
            with(cx, o.window, |window, cx| {
                shell.update(cx, |s, cx| s.sweep_merged_worktrees(window, cx));
            });
            wait_until(cx, "the sweep", |cx| {
                !cx.update(|cx| o.shell.read(cx).general.sweeping)
            });
        }

        fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
            with(cx, o.window, |window, cx| crate::toast::texts(window, cx))
        }

        #[gpui_kit::test]
        fn a_merged_clean_idle_worktree_is_removed_and_its_branch_kept(cx: &mut TestAppContext) {
            let (o, _trees) = open_repo(cx, "");
            let (_, worktree) = merged_session(cx, &o, "one");
            let (_, dirty) = merged_session(cx, &o, "two");
            write(&dirty, "scratch.txt", "not committed\n");
            let (served, used) = merged_session(cx, &o, "three");
            crate::background_tasks::tests::give_task(cx, &o, &served);
            sweep(cx, &o);
            assert!(used.exists(), "a background task runs in it");
            assert!(!worktree.exists(), "the merged worktree is removed");
            assert!(dirty.exists(), "a worktree with changes is kept");
            let branches = std::process::Command::new("git")
                .args(["branch", "--format=%(refname:short)"])
                .current_dir(o.proj())
                .output()
                .unwrap();
            let branches = String::from_utf8_lossy(&branches.stdout).into_owned();
            assert!(branches.lines().any(|b| b == "agent/one"), "{branches}");
            let toasts = toasts(cx, &o);
            assert!(
                toasts.iter().any(|n| n.starts_with(
                    "Removed the worktree of Fake in proj: agent/one was merged into"
                )),
                "{toasts:?}"
            );
            assert!(!toasts.iter().any(|n| n.contains("agent/two")));
            assert!(
                cx.update(|cx| o.shell.read(cx).notices.is_empty()),
                "no banner"
            );
        }

        #[gpui_kit::test]
        fn nothing_is_removed_when_the_folder_turns_it_off(cx: &mut TestAppContext) {
            let (o, _trees) = open_repo(cx, r#", "remove_after_merge": false"#);
            let (_, worktree) = merged_session(cx, &o, "one");
            sweep(cx, &o);
            assert!(worktree.exists());
        }

        #[gpui_kit::test]
        fn settings_changed_on_the_page_apply_without_a_restart(cx: &mut TestAppContext) {
            let o = open_two(cx, "", json!({}), "");
            open_page(cx, &o);
            click(cx, o.window, "general-save-2");
            assert_eq!(
                cx.update(|cx| o.shell.read(cx).editors.read(cx).auto_save()),
                AutoSave::OnFocusChange
            );
            click(cx, o.window, "general-switch-confirm");
            assert!(!cx.update(|cx| o.shell.read(cx).editor_settings().confirm_close_unsaved));
            click(cx, o.window, "general-switch-ignore");
            assert_eq!(files_show_target(cx, &o), (false, false));
        }
    }

    /// `060` FR-013.
    #[gpui_kit::test]
    fn an_untitled_workspace_has_settings_of_its_own(cx: &mut TestAppContext) {
        let o = crate::files::tests::open_proj(cx, |_| {});
        let other = o.dir.path().join("other");
        std::fs::create_dir_all(&other).unwrap();
        with(cx, o.window, |w, cx| {
            o.shell.update(cx, |s, cx| s.add_folder(other, w, cx))
        });
        cx.run_until_parked();
        open_page(cx, &o);
        click(cx, o.window, "general-scope-workspace");
        assert_eq!(scope(cx, &o), GeneralScope::Workspace);
        click(cx, o.window, "general-switch-ignore");
        let file = cx.update(|cx| o.shell.read(cx).workspace.file.clone().unwrap());
        assert!(read(&file).contains("\"hide_ignored\": true"));
    }
}
