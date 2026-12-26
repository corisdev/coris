//! Settings › Git (`026-settings-git`): how the Git Graph shows a
//! repository, layered like General, and the per-repository user details and
//! remotes. The graph keys live in `coris_settings`; reads of a repository's
//! config and remotes are `coris_git`'s, and the writes run through the git
//! panel, which owns the trust check and the error dialog.

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use coris_git::{GitError, Identity, IdentityField, RemoteEdit, RemoteInfo, mask_url};
use coris_settings::{GraphBranches, GraphSettings, PullRequestSettings};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Subscription, TestSupportExt as _, Window, deferred, div, relative,
};
use serde_json::Value;

use crate::Shell;
use crate::dialog;
use crate::general_view::{GeneralScope, RowSpec, dropdown_chip, field};
use crate::git_panel::{ConfigOp, RepoId};
use crate::icons::{Codicon, codicon};
use crate::settings_view::{SettingsSection, short_path};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};

/// What the per-repository groups show.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RepoState {
    /// The first read has not finished.
    #[default]
    Reading,
    /// The folder (or, at a wider scope, every folder) is not a repository.
    NotARepository,
    Loaded {
        identity: Identity,
        remotes: Vec<RemoteInfo>,
    },
    Failed(String),
}

/// A remote's Fetch or Prune button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RemoteOp {
    Fetch,
    Prune,
}

/// The page's state, kept by the shell (data-model.md "Page state").
#[derive(Default)]
pub struct GitPage {
    /// The workspace folder whose repository the per-repository groups show.
    pub root: Option<PathBuf>,
    pub repo: RepoState,
    /// Fetch and Prune calls running, by remote.
    pub busy: HashSet<(String, RemoteOp)>,
    /// The Initial branches menu is open.
    pub branches_menu: bool,
    /// The open menu of Pull request creation, by its row id (`031`).
    pub pr_menu: Option<&'static str>,
    pub(crate) pr_branch_field: Option<Entity<InputState>>,
    name_field: Option<Entity<InputState>>,
    email_field: Option<Entity<InputState>>,
    subscriptions: Vec<Subscription>,
    generation: u64,
}

const BRANCHES: [(GraphBranches, &str, &str); 3] = [
    (GraphBranches::All, "all", "Show All"),
    (
        GraphBranches::CurrentAndMain,
        "current_and_main",
        "Current and main",
    ),
    (GraphBranches::Current, "current", "Current only"),
];

/// What the SAVED AS card shows (research R12): the scope's file, the graph
/// keys as JSON, then the per-repository note or the repository's `[user]`.
fn saved_as(
    file: &str,
    graph: &GraphSettings,
    pull: &PullRequestSettings,
    repo: Option<(&str, Option<&Identity>)>,
) -> String {
    let json = serde_json::to_string_pretty(graph).unwrap_or_default();
    let mut text = format!("// {file}\n\"git\": {{ \"graph\": ");
    for (i, line) in json.lines().enumerate() {
        if i > 0 {
            text.push_str("\n  ");
        }
        text.push_str(line);
    }
    // The pull request keys a folder set (`031`), without the unset ones.
    let pull = serde_json::to_value(pull).unwrap_or_default();
    let set: serde_json::Map<String, Value> = pull
        .as_object()
        .into_iter()
        .flatten()
        // The status is the user's own (`074`).
        .filter(|(k, v)| !v.is_null() && *k != "status")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if repo.is_some() && !set.is_empty() {
        text.push_str(&format!(",\n  \"pull_request\": {}", Value::Object(set)));
    }
    text.push_str(" }");
    match repo {
        None => text.push_str(
            "\n// Remotes, user details, issue linking and\n// pull requests are saved per \
             repository.",
        ),
        Some((folder, identity)) => {
            text.push_str(&format!(
                "\n# {folder}/.git/config (written by Git)\n[user]"
            ));
            let local: Vec<(&str, &str)> = identity
                .map(|identity| {
                    [("name", &identity.name), ("email", &identity.email)]
                        .into_iter()
                        .filter(|(_, v)| v.local)
                        .filter_map(|(k, v)| v.value.as_deref().map(|v| (k, v)))
                        .collect()
                })
                .unwrap_or_default();
            if local.is_empty() {
                text.push_str("  # nothing set, global values apply");
            }
            for (key, value) in local {
                text.push_str(&format!("\n    {key} = {value}"));
            }
        }
    }
    text
}

/// "default", "read only", both, or nothing.
fn remote_note(remote: &RemoteInfo) -> String {
    let read_only = remote.push_url.as_deref() == Some("no_push");
    match (remote.default, read_only) {
        (true, true) => "default · read only".into(),
        (true, false) => "default".into(),
        (false, true) => "read only".into(),
        (false, false) => String::new(),
    }
}

impl Shell {
    /// The two user detail fields; they write on Enter and on blur.
    pub(crate) fn init_git_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Not set"));
        let email = cx.new(|cx| InputState::new(window, cx).placeholder("Not set"));
        let mut subscriptions = Vec::new();
        for (state, kind) in [(&name, IdentityField::Name), (&email, IdentityField::Email)] {
            subscriptions.push(cx.subscribe_in(
                state,
                window,
                move |this, state, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let text = state.read(cx).value().to_string();
                        this.commit_identity(kind, text, window, cx);
                    }
                },
            ));
        }
        let branch = cx.new(|cx| InputState::new(window, cx).placeholder("Not set"));
        subscriptions.push(cx.subscribe_in(
            &branch,
            window,
            |this, state, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    let text = state.read(cx).value().trim().to_owned();
                    this.commit_pr_branch(text, window, cx);
                }
            },
        ));
        self.git_page.name_field = Some(name);
        self.git_page.email_field = Some(email);
        self.git_page.pr_branch_field = Some(branch);
        self.git_page.subscriptions = subscriptions;
    }

    /// Opens Settings at Git; `root` selects that folder's scope.
    pub(crate) fn open_git_settings(
        &mut self,
        root: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(cx);
        self.settings_section = SettingsSection::Git;
        match root {
            Some(root) => self.select_general_scope(GeneralScope::Folder(root), window, cx),
            None => self.read_git_page(window, cx),
        }
    }

    /// The repository the per-repository groups show: the selected folder's,
    /// else the first folder that is a repository.
    fn git_page_repo(&self, cx: &Context<Self>) -> Option<(RepoId, PathBuf)> {
        let repos = &self.git.read(cx).repos;
        match &self.general.scope {
            GeneralScope::Folder(root) => repos
                .iter()
                .position(|b| &b.folder == root)
                .map(|ix| (ix, root.clone())),
            _ => repos.first().map(|b| (0, b.folder.clone())),
        }
    }

    /// Reads the user details and remotes in the background.
    pub(crate) fn read_git_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.git_page.generation += 1;
        let generation = self.git_page.generation;
        let Some((ix, root)) = self.git_page_repo(cx) else {
            self.git_page.root = None;
            self.git_page.repo = RepoState::NotARepository;
            cx.notify();
            return;
        };
        if self.git_page.root.as_ref() != Some(&root)
            || !matches!(self.git_page.repo, RepoState::Loaded { .. })
        {
            self.git_page.repo = RepoState::Reading;
        }
        self.git_page.root = Some(root);
        let repo = self.git.read(cx).repos[ix].repo.clone();
        let task = cx
            .background_executor()
            .spawn(async move { Ok::<_, GitError>((repo.identity()?, repo.remotes()?)) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                if this.git_page.generation != generation {
                    return;
                }
                this.git_page.repo = match result {
                    Ok((identity, remotes)) => RepoState::Loaded { identity, remotes },
                    Err(error) => RepoState::Failed(error.to_string()),
                };
                this.load_identity_fields(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// A call of block `repo` finished: its buttons stop and, while the page
    /// shows it, it is read again.
    pub(crate) fn git_page_status_changed(
        &mut self,
        repo: RepoId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = self.git.read(cx).repos.get(repo).map(|b| b.folder.clone());
        if folder.is_none() || folder != self.git_page.root {
            return;
        }
        let running = self.git.read(cx).repos[repo].busy;
        if !running {
            self.git_page.busy.clear();
        }
        if self.settings_tab && self.settings_section == SettingsSection::Git {
            self.read_git_page(window, cx);
        }
    }

    /// Destination branch: written at the folder's scope; blank removes it
    /// (`031` R8).
    fn commit_pr_branch(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.general.scope, GeneralScope::Folder(_)) {
            return;
        }
        let key = "git.pull_request.destination_branch";
        let current = self
            .settings
            .resolve_at(self.general.scope.scope())
            .git
            .pull_request
            .destination_branch;
        if current.as_deref().unwrap_or_default() == text {
            return;
        }
        if text.is_empty() {
            self.reset_general(key, window, cx);
        } else {
            self.write_general(key, Value::String(text), window, cx);
        }
    }

    /// The effective values in the fields: the repository's own, else the
    /// global one Git uses.
    fn load_identity_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let branch = self
            .settings
            .resolve_at(self.general.scope.scope())
            .git
            .pull_request
            .destination_branch
            .unwrap_or_default();
        if let Some(state) = &self.git_page.pr_branch_field {
            state.update(cx, |state, cx| state.set_value(branch, window, cx));
        }
        let RepoState::Loaded { identity, .. } = &self.git_page.repo else {
            return;
        };
        for (state, kind) in [
            (&self.git_page.name_field, IdentityField::Name),
            (&self.git_page.email_field, IdentityField::Email),
        ] {
            let text = identity.get(kind).value.clone().unwrap_or_default();
            if let Some(state) = state {
                state.update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
    }

    /// A changed field sets the value for the repository; blank removes it.
    fn commit_identity(
        &mut self,
        kind: IdentityField,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let RepoState::Loaded { identity, .. } = &self.git_page.repo else {
            return;
        };
        if !matches!(self.general.scope, GeneralScope::Folder(_)) {
            return;
        }
        let current = identity.get(kind);
        let text = text.trim();
        let value = if text.is_empty() {
            if !current.local {
                return;
            }
            None
        } else if current.value.as_deref() == Some(text) {
            return;
        } else {
            Some(text.to_owned())
        };
        self.run_git_config(ConfigOp::SetIdentity(kind, value), window, cx);
    }

    fn run_git_config(&mut self, op: ConfigOp, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ix, _)) = self.git_page_repo(cx) else {
            return;
        };
        self.git
            .update(cx, |git, cx| git.run_config(ix, op, window, cx));
    }

    fn remote_action(
        &mut self,
        name: String,
        op: RemoteOp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.git_page.busy.insert((name.clone(), op));
        let call = match op {
            RemoteOp::Fetch => ConfigOp::FetchRemote(name),
            RemoteOp::Prune => ConfigOp::PruneRemote(name),
        };
        self.run_git_config(call, window, cx);
        cx.notify();
    }

    /// Add remote (`None`) or Edit remote.
    fn open_remote_dialog(
        &mut self,
        current: Option<RemoteInfo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity().downgrade();
        let old = current.as_ref().map(|r| r.name.clone());
        let current = current.map(|r| RemoteEdit {
            name: r.name,
            fetch_url: r.fetch_url,
            push_url: r.push_url,
        });
        dialog::remote_form(
            dialog::RemoteForm {
                current,
                on_save: Rc::new(move |edit, window, cx| {
                    let op = match &old {
                        Some(old) => ConfigOp::EditRemote(old.clone(), edit),
                        None => ConfigOp::AddRemote(edit),
                    };
                    shell
                        .update(cx, |this, cx| this.run_git_config(op, window, cx))
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    fn confirm_delete_remote(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity().downgrade();
        let remote = name.clone();
        dialog::destructive(
            dialog::Destructive {
                typed: None,
                title: format!("Delete remote {name}?").into(),
                names: Vec::new(),
                consequence: "Its remote-tracking branches are deleted too. The repository on \
                              the server is not touched."
                    .into(),
                confirm: "Delete".into(),
                on_confirm: Rc::new(move |window, cx| {
                    let op = ConfigOp::RemoveRemote(remote.clone());
                    shell
                        .update(cx, |this, cx| this.run_git_config(op, window, cx))
                        .ok();
                }),
            },
            window,
            cx,
        );
    }

    /// The status bar's "Saved to …" while Git is active.
    pub(crate) fn git_saved_to(&self) -> Option<String> {
        let scope = self.general.scope.scope();
        let file = self.settings.file(scope).map(short_path);
        match &self.general.scope {
            GeneralScope::Folder(root) => {
                let config = short_path(&root.join(".git").join("config"));
                Some(match file {
                    Some(file) => format!("{file} and {config}"),
                    None => config,
                })
            }
            _ => file,
        }
    }

    pub(crate) fn git_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let scope = self.general.scope.clone();
        let graph = self.settings.resolve_at(scope.scope()).git.graph;
        let locked = !matches!(scope, GeneralScope::Folder(_));
        let folder = self
            .git_page
            .root
            .as_deref()
            .map(|root| self.folder_name(root))
            .unwrap_or_default();

        let note = match &scope {
            GeneralScope::User => "Your defaults for every repository. The groups marked \
                                   “per repository” need a folder."
                .to_owned(),
            GeneralScope::Workspace => "Defaults for the folders of this workspace. The groups \
                                        marked “per repository” need a folder."
                .to_owned(),
            GeneralScope::Folder(root) => format!(
                "The repository in {}. A dot marks a setting changed here.",
                self.folder_name(root)
            ),
        };

        let graph_section = self.general_section(
            "git-graph",
            "GRAPH",
            vec![
                RowSpec::new(
                    "git-branches",
                    "Initial branches",
                    "When the graph opens",
                    Some("git.graph.branches"),
                    self.branches_control(graph.branches, cx),
                ),
                self.switch_row(
                    "git-stashes",
                    "Show stashes",
                    "Stashes appear as their own rows",
                    "git.graph.show_stashes",
                    graph.show_stashes,
                    cx,
                ),
                self.switch_row(
                    "git-tags",
                    "Show tags",
                    "Tag chips next to the commit they point at",
                    "git.graph.show_tags",
                    graph.show_tags,
                    cx,
                ),
                self.switch_row(
                    "git-reflog",
                    "Include reflog-only commits",
                    "Not reachable from a branch or tag",
                    "git.graph.include_reflog_commits",
                    graph.include_reflog_commits,
                    cx,
                ),
                self.switch_row(
                    "git-firstp",
                    "First parent only",
                    "Hides the commits a merge brought in",
                    "git.graph.first_parent_only",
                    graph.first_parent_only,
                    cx,
                ),
            ],
            cx,
        );

        let identity = match &self.git_page.repo {
            RepoState::Loaded { identity, .. } => Some(identity),
            _ => None,
        };
        let user = self.repo_section(
            "user",
            "USER DETAILS · PER REPOSITORY",
            locked,
            None,
            self.repo_body(
                "user",
                || {
                    let rows = [
                        (IdentityField::Name, "git-uname", "User name"),
                        (IdentityField::Email, "git-uemail", "User email"),
                    ];
                    rows.into_iter()
                        .enumerate()
                        .map(|(i, (kind, id, name))| {
                            self.identity_row(kind, id, name, identity, i == 0, cx)
                        })
                        .collect()
                },
                &folder,
            ),
            cx,
        );

        let file = match &scope {
            GeneralScope::Folder(_) => format!("{folder}/.coris/settings.json"),
            _ => self
                .settings
                .file(scope.scope())
                .map(short_path)
                .unwrap_or_else(|| "unsaved workspace".to_owned()),
        };
        let pull = self.settings.resolve_at(scope.scope()).git.pull_request;
        let saved = saved_as(
            &file,
            &graph,
            &pull,
            (!locked).then_some((folder.as_str(), identity)),
        );
        let saved_section = div()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_CAPTION_GAP))
            .child(caption("SAVED AS"))
            .child(
                div()
                    .id("git-saved-as")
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
            )
            .into_any_element();

        let remotes_section = self.repo_section(
            "remotes",
            "REMOTES · PER REPOSITORY",
            locked,
            None,
            self.repo_body("remotes", || self.remote_rows(&folder, cx), &folder),
            cx,
        );
        let issues = self.repo_section(
            "issues",
            "ISSUE LINKING · PER REPOSITORY",
            locked,
            Some("Issue linking comes with commit links"),
            self.issue_rows(cx),
            cx,
        );
        let status = self.general_section(
            "pull-status",
            "PULL REQUEST STATUS \u{b7} USER ONLY",
            vec![self.switch_row(
                "pr-status",
                "Show status from GitHub",
                "Reads checks and reviews with gh, GitHub\u{2019}s own tool.",
                "git.pull_request.status",
                pull.status,
                cx,
            )],
            cx,
        );
        let pulls = self.repo_section(
            "pulls",
            "PULL REQUEST CREATION · PER REPOSITORY",
            locked,
            None,
            self.repo_body("pulls", || self.pull_rows(locked, cx), &folder),
            cx,
        );

        let open_graph = self.git_page_repo(cx).map(|(ix, _)| ix);
        div()
            .id("git-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_GAP))
            .child(self.scope_row(cx))
            .child(
                div()
                    .id("git-scope-note")
                    .mt(size(-theme::GENERAL_GAP + theme::SPACE_8))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(note.clone())
                    .child(note)
                    .test_support(),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::SPACE_12))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(crate::settings_view::section_head(
                                "Git",
                                "How the Git Graph shows a repository, who commits in it, where it \
                         pushes, and how issues and pull requests are linked.",
                            )),
                    )
                    .children(open_graph.map(|ix| {
                        chip()
                            .id("git-open-graph")
                            .flex_shrink_0()
                            .h(size(theme::FIELD_HEIGHT))
                            .px(size(theme::SPACE_10))
                            .rounded(size(theme::RADIUS_BUTTON))
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .gap(size(theme::SPACE_6))
                            .cursor_pointer()
                            .child(codicon(
                                Codicon::GitBranch,
                                theme::GIT_ACTION_ICON,
                                theme::MUTED,
                            ))
                            .child("Open Git Graph")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.open_graph(ix, cx)
                            }))
                            .test_support()
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(size(theme::GENERAL_COLUMN_GAP))
                    .child(column_with(1., [graph_section, user, saved_section]))
                    .child(column_with(
                        theme::GIT_RIGHT_COLUMN_FLEX,
                        [remotes_section, issues, pulls, status],
                    )),
            )
            .test_support()
            .into_any_element()
    }

    /// The Initial branches chip and its menu.
    fn branches_control(&self, current: GraphBranches, cx: &mut Context<Self>) -> AnyElement {
        let label = BRANCHES
            .iter()
            .find(|(b, ..)| *b == current)
            .map_or("Show All", |(.., label)| label);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_chip("git-branches-chip", label.to_owned())
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.git_page.branches_menu = !this.git_page.branches_menu;
                        cx.notify();
                    }))
                    .test_support(),
            )
            .when(self.git_page.branches_menu, |this| {
                this.child(deferred(
                    div()
                        .id("git-branches-menu")
                        .absolute()
                        .top(size(theme::FIELD_HEIGHT + theme::SPACE_4))
                        .right_0()
                        .w(size(theme::GIT_BRANCHES_MENU_WIDTH))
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
                        .children(BRANCHES.iter().map(|(value, key, label)| {
                            let checked = *value == current;
                            let key = *key;
                            div()
                                .id(SharedString::from(format!("git-branches-{key}")))
                                .h(size(theme::MENU_ITEM_HEIGHT))
                                .px(size(theme::SPACE_12))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|r| r.bg(color(theme::SELECTED)))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .aria_label(*label)
                                .aria_selected(checked)
                                .child(div().flex_1().child(*label))
                                .child(div().text_color(color(theme::SUCCESS)).child(if checked {
                                    "\u{2713}"
                                } else {
                                    ""
                                }))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.git_page.branches_menu = false;
                                    this.write_general(
                                        "git.graph.branches",
                                        Value::String(key.to_owned()),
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

    /// The rows of a per-repository card, or the line that says why there
    /// are none.
    fn repo_body(
        &self,
        id: &'static str,
        rows: impl FnOnce() -> Vec<AnyElement>,
        folder: &str,
    ) -> Vec<AnyElement> {
        let line = |text: String| {
            vec![
                div()
                    .id(SharedString::from(format!("git-message-{id}")))
                    .px(size(theme::GENERAL_ROW_PADDING_LEFT))
                    .py(size(theme::SPACE_12))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(text.clone())
                    .child(text)
                    .test_support()
                    .into_any_element(),
            ]
        };
        match &self.git_page.repo {
            RepoState::Loaded { .. } => rows(),
            RepoState::Reading => line("Reading…".to_owned()),
            RepoState::Failed(error) => line(format!("Could not read the repository: {error}")),
            RepoState::NotARepository => match &self.general.scope {
                GeneralScope::Folder(root) => line(format!(
                    "{} is not a Git repository.",
                    self.folder_name(root)
                )),
                _ if folder.is_empty() => {
                    line("No folder of this workspace is a Git repository.".to_owned())
                }
                _ => Vec::new(),
            },
        }
    }

    /// A per-repository caption and card: locked at a wider scope, or
    /// disabled with `unavailable` as the reason.
    fn repo_section(
        &self,
        id: &'static str,
        title: &'static str,
        locked: bool,
        unavailable: Option<&'static str>,
        rows: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dimmed = locked || unavailable.is_some();
        let first_folder = self.workspace.projects.first().map(|p| p.root.clone());
        div()
            .id(SharedString::from(format!("git-section-{id}")))
            .flex()
            .flex_col()
            .gap(size(theme::GENERAL_CAPTION_GAP))
            .child(
                caption(title)
                    .when(locked, |c| {
                        c.child(
                            div()
                                .id(SharedString::from(format!("git-lock-{id}")))
                                .flex()
                                .child(codicon(Codicon::Lock, theme::GENERAL_LOCK, theme::SUBTLE))
                                .test_support(),
                        )
                        .child(div().flex_1())
                        .children(first_folder.map(|root| {
                            div()
                                .id(SharedString::from(format!("git-pick-folder-{id}")))
                                .text_size(theme::text(theme::TEXT_SM))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(color(theme::PRIMARY))
                                .cursor_pointer()
                                .child("Pick a folder to edit")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.select_general_scope(
                                        GeneralScope::Folder(root.clone()),
                                        window,
                                        cx,
                                    )
                                }))
                                .test_support()
                        }))
                    })
                    .when_some(unavailable.filter(|_| !locked), |c, reason| {
                        c.child(div().flex_1()).child(
                            div()
                                .id(SharedString::from(format!("git-unavailable-{id}")))
                                .text_size(theme::text(theme::TEXT_SM))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(color(theme::SUBTLE))
                                .child("Not available yet")
                                .tooltip(move |window, cx| Tooltip::new(reason).build(window, cx))
                                .test_support(),
                        )
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("git-card-{id}")))
                    .flex()
                    .flex_col()
                    .rounded(size(theme::RADIUS_CARD))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::PANEL))
                    .overflow_hidden()
                    .when(dimmed, |c| {
                        c.opacity(theme::GENERAL_LOCKED_OPACITY)
                            .occlude()
                            .aria_description("disabled")
                    })
                    .children(rows)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }

    fn identity_row(
        &self,
        kind: IdentityField,
        id: &'static str,
        name: &'static str,
        identity: Option<&Identity>,
        first: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let value = identity.map(|i| i.get(kind).clone()).unwrap_or_default();
        let from = match (value.local, value.value.is_some()) {
            (false, true) => Some("· global"),
            _ => None,
        };
        let state = match kind {
            IdentityField::Name => self.git_page.name_field.as_ref(),
            IdentityField::Email => self.git_page.email_field.as_ref(),
        };
        let field_id = match kind {
            IdentityField::Name => "git-uname-field",
            IdentityField::Email => "git-uemail-field",
        };
        let control = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::GENERAL_ROW_GAP))
            .when(value.local, |c| {
                c.child(
                    chip()
                        .id(SharedString::from(format!("{id}-remove")))
                        .cursor_pointer()
                        .child("Remove")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.run_git_config(ConfigOp::SetIdentity(kind, None), window, cx)
                        }))
                        .test_support(),
                )
            })
            .child(field(field_id, state, cx))
            .into_any_element();
        let mut spec = RowSpec::new(id, name, kind.key(), None, control);
        spec.marks = Some((value.local, from));
        self.general_row(spec, first, false, cx)
    }

    fn remote_rows(&self, folder: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let RepoState::Loaded { remotes, .. } = &self.git_page.repo else {
            return Vec::new();
        };
        let mono = Fonts::mono(cx);
        let mut rows = vec![
            div()
                .h(size(theme::GIT_REMOTE_HEADER_HEIGHT))
                .flex()
                .items_center()
                .gap(size(theme::GENERAL_ROW_GAP))
                .pl(size(theme::GENERAL_ROW_PADDING_LEFT))
                .pr(size(theme::GENERAL_ROW_PADDING_RIGHT))
                .border_b_1()
                .border_color(color(theme::BORDER))
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::SUBTLE))
                .child(div().w(size(theme::GIT_REMOTE_NAME_WIDTH)).child("REMOTE"))
                .child(div().flex_1().child("URL"))
                .child("ACTIONS")
                .into_any_element(),
        ];
        for remote in remotes {
            let name = remote.name.clone();
            let push = match remote.push_url.as_deref() {
                None => ("same as fetch".to_owned(), theme::SUBTLE),
                Some("no_push") => ("no_push".to_owned(), theme::WARNING),
                Some(url) => (mask_url(url), theme::FOREGROUND),
            };
            let url_line = |label: &'static str, text: String, tint: u32| {
                div()
                    .flex()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(
                        div()
                            .w(size(theme::GIT_REMOTE_URL_LABEL))
                            .flex_shrink_0()
                            .text_color(color(theme::SUBTLE))
                            .child(label),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_color(color(tint))
                            .child(text),
                    )
            };
            let busy = |op: RemoteOp| self.git_page.busy.contains(&(name.clone(), op));
            let action = |suffix: &'static str,
                          tip: &'static str,
                          glyph: Codicon,
                          tint: u32,
                          running: bool| {
                div()
                    .id(SharedString::from(format!("git-remote-{name}-{suffix}")))
                    .w(size(theme::GIT_ACTION_WIDTH))
                    .h(size(theme::FIELD_HEIGHT))
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_FILTER))
                    .cursor_pointer()
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .aria_label(tip)
                    .child(if running {
                        crate::widgets::spinning(
                            codicon(Codicon::Loading, theme::GIT_ACTION_ICON, tint),
                            "git-remote-spinner",
                        )
                    } else {
                        codicon(glyph, theme::GIT_ACTION_ICON, tint).into_any_element()
                    })
                    .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
            };
            let (fetch_name, prune_name, edit_remote, delete_name) =
                (name.clone(), name.clone(), remote.clone(), name.clone());
            let note = remote_note(remote);
            rows.push(
                div()
                    .id(SharedString::from(format!("git-remote-{name}")))
                    .h(theme::room_for_two(theme::GIT_REMOTE_ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(size(theme::GENERAL_ROW_GAP))
                    .pl(size(theme::GENERAL_ROW_PADDING_LEFT))
                    .pr(size(theme::SPACE_8))
                    .border_b_1()
                    .border_color(color(theme::BORDER))
                    .child(
                        div()
                            .w(size(theme::GIT_REMOTE_NAME_WIDTH))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(theme::code(theme::TEXT_BASE))
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("git-remote-{name}-note")))
                                    .text_size(theme::text(theme::TEXT_XS))
                                    .text_color(color(theme::SUBTLE))
                                    .aria_label(note.clone())
                                    .child(note)
                                    .test_support(),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("git-remote-{name}-urls")))
                            .flex_1()
                            .min_w_0()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .line_height(theme::code_line(
                                theme::GIT_URL_LINE_HEIGHT,
                                theme::TEXT_SM,
                            ))
                            .aria_label(format!(
                                "fetch {} push {}",
                                mask_url(&remote.fetch_url),
                                push.0
                            ))
                            .child(url_line(
                                "fetch",
                                mask_url(&remote.fetch_url),
                                theme::FOREGROUND,
                            ))
                            .child(url_line("push", push.0.clone(), push.1))
                            .test_support(),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .gap(size(theme::SPACE_2))
                            .child(
                                action(
                                    "fetch",
                                    "Fetch from this remote",
                                    Codicon::RepoFetch,
                                    theme::MUTED,
                                    busy(RemoteOp::Fetch),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.remote_action(
                                        fetch_name.clone(),
                                        RemoteOp::Fetch,
                                        window,
                                        cx,
                                    )
                                }))
                                .test_support(),
                            )
                            .child(
                                action(
                                    "prune",
                                    "Prune deleted remote branches",
                                    Codicon::ClearAll,
                                    theme::MUTED,
                                    busy(RemoteOp::Prune),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.remote_action(
                                        prune_name.clone(),
                                        RemoteOp::Prune,
                                        window,
                                        cx,
                                    )
                                }))
                                .test_support(),
                            )
                            .child(
                                action("edit", "Edit remote", Codicon::Edit, theme::MUTED, false)
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.open_remote_dialog(
                                                Some(edit_remote.clone()),
                                                window,
                                                cx,
                                            )
                                        },
                                    ))
                                    .test_support(),
                            )
                            .child(
                                action(
                                    "delete",
                                    "Delete remote",
                                    Codicon::Trash,
                                    theme::DANGER,
                                    false,
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.confirm_delete_remote(delete_name.clone(), window, cx)
                                }))
                                .test_support(),
                            ),
                    )
                    .test_support()
                    .into_any_element(),
            );
        }
        let stored = format!("Stored by Git in {folder}/.git/config");
        rows.push(
            div()
                .h(size(theme::GIT_REMOTE_FOOTER_HEIGHT))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .pl(size(theme::GENERAL_ROW_PADDING_LEFT))
                .pr(size(theme::SPACE_10))
                .child(
                    div()
                        .flex_1()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(stored),
                )
                .child(
                    chip()
                        .id("git-remote-add")
                        .h(size(theme::FIELD_HEIGHT))
                        .gap(size(theme::SPACE_4))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .cursor_pointer()
                        .child(codicon(Codicon::Add, theme::GIT_ACTION_ICON, theme::MUTED))
                        .child("Add remote")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_remote_dialog(None, window, cx)
                        }))
                        .test_support(),
                )
                .into_any_element(),
        );
        rows
    }

    /// Drawn as the design, not wired yet (FR-003, research R9).
    fn issue_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = [
            (
                "git-issue-link",
                "Link issue numbers in commit messages",
                "In the graph, commit details and session summaries",
                "Off",
            ),
            (
                "git-issue-pattern",
                "Issue pattern",
                "Regular expression; the first group is the number",
                "#(\\d+)",
            ),
            (
                "git-issue-url",
                "Issue URL",
                "$1 is replaced with the number",
                "Not set",
            ),
        ];
        self.static_rows(&rows, cx)
    }

    /// Provider, Source, Destination and Destination branch (`031` R8),
    /// written at the folder's scope.
    fn pull_rows(&self, locked: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let pr = self
            .settings
            .resolve_at(self.general.scope.scope())
            .git
            .pull_request;
        let remotes: &[RemoteInfo] = match &self.git_page.repo {
            RepoState::Loaded { remotes, .. } => remotes,
            _ => &[],
        };
        let described = |remote: &RemoteInfo| match coris_git::web_repository(&remote.fetch_url) {
            Some(repo) => format!("{} · {repo}", remote.name),
            None => remote.name.clone(),
        };
        let remote_label = |name: Option<&str>, none: &str| match name {
            None => none.to_owned(),
            Some(name) => remotes
                .iter()
                .find(|r| r.name == name)
                .map_or_else(|| format!("{name} (missing)"), described),
        };
        let remote_options = |none: &'static str| {
            std::iter::once((none.to_owned(), None))
                .chain(
                    remotes
                        .iter()
                        .map(|r| (described(r), Some(Value::String(r.name.clone())))),
                )
                .collect::<Vec<_>>()
        };
        let provider = match pr.provider {
            None => "From the remote",
            Some(coris_settings::PullRequestProvider::GitHub) => "GitHub",
            Some(coris_settings::PullRequestProvider::GitLab) => "GitLab",
        };
        let rows = [
            (
                "git-pr-provider",
                "Provider",
                "Where \u{201c}Create pull request\u{201d} opens",
                "git.pull_request.provider",
                provider.to_owned(),
                vec![
                    ("From the remote".to_owned(), None),
                    ("GitHub".to_owned(), Some(Value::from("github"))),
                    ("GitLab".to_owned(), Some(Value::from("gitlab"))),
                ],
            ),
            (
                "git-pr-source",
                "Source",
                "The remote and repository your branch is pushed to",
                "git.pull_request.source",
                remote_label(pr.source.as_deref(), "Default remote"),
                remote_options("Default remote"),
            ),
            (
                "git-pr-destination",
                "Destination",
                "The remote and repository that receive the pull request",
                "git.pull_request.destination",
                remote_label(pr.destination.as_deref(), "Same as source"),
                remote_options("Same as source"),
            ),
        ];
        let mut out: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, hint, key, label, options))| {
                let control = self.pr_menu_control(id, key, label, options, locked, cx);
                self.general_row(
                    RowSpec::new(id, name, hint, Some(key), control),
                    i == 0,
                    locked,
                    cx,
                )
            })
            .collect();
        let field = field(
            "git-pr-branch-field",
            self.git_page.pr_branch_field.as_ref(),
            cx,
        );
        out.push(self.general_row(
            RowSpec::new(
                "git-pr-branch",
                "Destination branch",
                "Preselected as the base",
                Some("git.pull_request.destination_branch"),
                field,
            ),
            false,
            locked,
            cx,
        ));
        out
    }

    /// A chip whose menu writes `key` at the folder's scope; the `None`
    /// choice removes it.
    fn pr_menu_control(
        &self,
        id: &'static str,
        key: &'static str,
        label: String,
        options: Vec<(String, Option<Value>)>,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.git_page.pr_menu == Some(id);
        div()
            .relative()
            .flex_shrink_0()
            .child(
                dropdown_chip(SharedString::from(format!("{id}-chip")), label.clone())
                    .when(!locked, |chip| {
                        chip.cursor_pointer().on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.git_page.pr_menu = (!open).then_some(id);
                                cx.notify();
                            },
                        ))
                    })
                    .test_support(),
            )
            .when(open, |this| {
                this.child(deferred(
                    div()
                        .id(SharedString::from(format!("{id}-menu")))
                        .absolute()
                        .top(size(theme::FIELD_HEIGHT + theme::SPACE_4))
                        .right_0()
                        .w(size(theme::GIT_BRANCHES_MENU_WIDTH))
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
                        .children(options.into_iter().enumerate().map(|(n, (text, value))| {
                            let checked = text == label;
                            div()
                                .id(SharedString::from(format!("{id}-{n}")))
                                .h(size(theme::MENU_ITEM_HEIGHT))
                                .px(size(theme::SPACE_12))
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|r| r.bg(color(theme::SELECTED)))
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .aria_label(SharedString::from(text.clone()))
                                .aria_selected(checked)
                                .child(div().flex_1().child(text))
                                .child(div().text_color(color(theme::SUCCESS)).child(if checked {
                                    "\u{2713}"
                                } else {
                                    ""
                                }))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.git_page.pr_menu = None;
                                    match value.clone() {
                                        Some(value) => this.write_general(key, value, window, cx),
                                        None => this.reset_general(key, window, cx),
                                    }
                                }))
                                .test_support()
                        }))
                        .test_support(),
                ))
            })
            .into_any_element()
    }

    fn static_rows(
        &self,
        rows: &[(&'static str, &'static str, &'static str, &'static str)],
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        rows.iter()
            .enumerate()
            .map(|(i, (id, name, hint, value))| {
                let control = chip()
                    .h(size(theme::FIELD_HEIGHT))
                    .px(size(theme::SPACE_10))
                    .text_size(theme::text(theme::TEXT_SM))
                    .child(*value)
                    .into_any_element();
                self.general_row(
                    RowSpec::new(id, name, *hint, None, control),
                    i == 0,
                    true,
                    cx,
                )
            })
            .collect()
    }
}

/// A section caption in the General style.
pub(crate) fn caption(text: &'static str) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

/// A column that takes `grow` shares of the row's width.
fn column_with<const N: usize>(grow: f32, sections: [AnyElement; N]) -> impl IntoElement {
    let mut column = div()
        .flex_basis(relative(0.))
        .min_w_0()
        .flex()
        .flex_col()
        .gap(size(theme::GENERAL_SECTION_GAP))
        .children(sections);
    column.style().flex_grow = Some(grow);
    column
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use coris_git::IdentityValue;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Focusable as _, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::general_view::tests::open_two;
    use crate::git_panel::tests::{click, label, present, with};

    fn identity(email: Option<(&str, bool)>) -> Identity {
        Identity {
            name: IdentityValue {
                value: Some("Global".into()),
                local: false,
            },
            email: email
                .map(|(v, local)| IdentityValue {
                    value: Some(v.into()),
                    local,
                })
                .unwrap_or_default(),
        }
    }

    #[test]
    fn saved_as_shows_the_graph_keys_and_the_local_user_values() {
        let graph = GraphSettings {
            first_parent_only: true,
            ..GraphSettings::default()
        };
        let pull = PullRequestSettings::default();
        let user = saved_as("~/.config/coris/settings.json", &graph, &pull, None);
        assert!(user.starts_with("// ~/.config/coris/settings.json\n\"git\": { \"graph\": {"));
        assert!(user.contains("\"first_parent_only\": true"));
        assert!(user.contains("saved per repository"));
        let order: Vec<usize> = ["branches", "show_stashes", "first_parent_only"]
            .iter()
            .map(|k| user.find(k).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] < w[1]), "schema order");

        let local = identity(Some(("you@work.example", true)));
        let folder = saved_as(
            "api/.coris/settings.json",
            &graph,
            &pull,
            Some(("api", Some(&local))),
        );
        assert!(!folder.contains("pull_request"));
        assert!(
            folder.contains(
                "# api/.git/config (written by Git)\n[user]\n    email = you@work.example"
            )
        );
        assert!(!folder.contains("name = Global"));

        let global = identity(None);
        let none = saved_as(
            "api/.coris/settings.json",
            &graph,
            &pull,
            Some(("api", Some(&global))),
        );
        assert!(none.contains("[user]  # nothing set, global values apply"));

        // The pull request keys a folder set (`031`).
        let pull = PullRequestSettings {
            source: Some("fork".into()),
            ..PullRequestSettings::default()
        };
        let set = saved_as(
            "api/.coris/settings.json",
            &graph,
            &pull,
            Some(("api", None)),
        );
        assert!(
            set.contains(",\n  \"pull_request\": {\"source\":\"fork\"} }"),
            "{set}"
        );
    }

    #[test]
    fn remote_notes() {
        let remote = |default, push: Option<&str>| RemoteInfo {
            name: "r".into(),
            fetch_url: "u".into(),
            push_url: push.map(str::to_owned),
            default,
        };
        assert_eq!(remote_note(&remote(true, None)), "default");
        assert_eq!(remote_note(&remote(false, Some("no_push"))), "read only");
        assert_eq!(
            remote_note(&remote(true, Some("no_push"))),
            "default · read only"
        );
        assert_eq!(remote_note(&remote(false, Some("x"))), "");
    }

    // ---- window tests ----

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    fn try_git(dir: &Path, args: &[&str]) -> Option<String> {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// `main`: base, "main work", and "merge topic" over "topic work", with
    /// `topic` deleted; a remote `origin` with a password in its URL and a
    /// read-only `upstream`.
    fn repository(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
        ] {
            git(proj, &["config", key, value]);
        }
        write(proj, "f.txt", "base\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        git(proj, &["switch", "-q", "-c", "topic"]);
        write(proj, "t.txt", "topic\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "topic work"]);
        git(proj, &["switch", "-q", "main"]);
        write(proj, "f.txt", "base\nmain\n");
        git(proj, &["commit", "-q", "-am", "main work"]);
        git(
            proj,
            &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"],
        );
        git(proj, &["branch", "-q", "-D", "topic"]);
        git(
            proj,
            &[
                "remote",
                "add",
                "origin",
                "https://u:secret@example.com/g.git",
            ],
        );
        git(
            proj,
            &["remote", "add", "upstream", "https://example.com/up.git"],
        );
        git(proj, &["config", "remote.upstream.pushurl", "no_push"]);
    }

    fn open_page(cx: &mut TestAppContext, o: &Opened) {
        click(cx, o.window, "title-settings");
        click(cx, o.window, "settings-nav-git");
        cx.run_until_parked();
        assert!(present(cx, o.window, "git-page"));
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    fn canonical(o: &Opened, name: &str) -> PathBuf {
        std::fs::canonicalize(o.dir.path().join(name)).unwrap()
    }

    fn summaries(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .graph
                .read(cx)
                .rows
                .iter()
                .map(|r| r.commit.summary.clone())
                .collect()
        })
    }

    fn type_text(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| w.input(&text, cx));
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |w, cx| w.press(&key, cx));
        cx.run_until_parked();
    }

    /// The first write in the test folder asks to trust it.
    fn trust(cx: &mut TestAppContext, o: &Opened) {
        assert!(present(cx, o.window, "dialog"), "the first write asks");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn graph_rows_write_their_keys_with_dot_origin_and_reset(cx: &mut TestAppContext) {
        let o = open_two(
            cx,
            "",
            json!({ "git": { "graph": { "show_tags": false } } }),
            "",
        );
        open_page(cx, &o);
        assert_eq!(label(cx, o.window, "general-switch-git-stashes"), "On");
        click(cx, o.window, "general-scope-folder-0");
        assert_eq!(
            label(cx, o.window, "git-scope-note"),
            "The repository in proj. A dot marks a setting changed here."
        );
        assert_eq!(
            label(cx, o.window, "general-from-git-tags"),
            "From Workspace"
        );
        assert_eq!(label(cx, o.window, "general-switch-git-tags"), "Off");
        assert_eq!(label(cx, o.window, "general-from-git-firstp"), "From User");

        let file = canonical(&o, "proj").join(".coris/settings.json");
        click(cx, o.window, "general-switch-git-firstp");
        assert!(read(&file).contains("\"first_parent_only\": true"));
        assert!(present(cx, o.window, "general-dot-git-firstp"));
        assert!(!present(cx, o.window, "general-from-git-firstp"));
        assert!(label(cx, o.window, "git-saved-as").contains("\"first_parent_only\": true"));
        click(cx, o.window, "general-reset-git-firstp");
        assert!(!read(&file).contains("first_parent_only"));
        assert!(!present(cx, o.window, "general-dot-git-firstp"));

        click(cx, o.window, "git-branches-chip");
        for key in ["all", "current_and_main", "current"] {
            assert!(
                present(cx, o.window, &format!("git-branches-{key}")),
                "{key}"
            );
        }
        click(cx, o.window, "git-branches-current");
        assert!(read(&file).contains("\"branches\": \"current\""));
        assert_eq!(label(cx, o.window, "git-branches-chip"), "Current only");

        // `proj` is not a repository: the groups say so.
        assert_eq!(
            label(cx, o.window, "git-message-user"),
            "proj is not a Git repository."
        );
        let config = short_path(&canonical(&o, "proj").join(".git").join("config"));
        assert_eq!(
            label(cx, o.window, "status-saved"),
            format!("Saved to {} and {config}", short_path(&file))
        );
    }

    #[gpui_kit::test]
    fn first_parent_only_reloads_the_graph(cx: &mut TestAppContext) {
        let o = open_proj(cx, repository);
        click(cx, o.window, "center-tab-Graph");
        cx.run_until_parked();
        assert!(summaries(cx, &o).contains(&"topic work".to_owned()));
        open_page(cx, &o);
        click(cx, o.window, "general-switch-git-firstp");
        cx.run_until_parked();
        assert_eq!(summaries(cx, &o), ["merge topic", "main work", "base"]);
        click(cx, o.window, "general-switch-git-firstp");
        cx.run_until_parked();
        assert!(summaries(cx, &o).contains(&"topic work".to_owned()));
    }

    /// `074` FR-004: on at first, and the user's own wherever the page is.
    #[gpui_kit::test]
    fn the_pull_request_status_is_switched_off_for_the_user(cx: &mut TestAppContext) {
        let o = open_proj(cx, repository);
        open_page(cx, &o);
        let down =
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-2000.)));
        with(cx, o.window, |w, cx| w.scroll("git-page", down, cx));
        assert_eq!(label(cx, o.window, "general-switch-pr-status"), "On");
        click(cx, o.window, "general-switch-pr-status");
        assert_eq!(label(cx, o.window, "general-switch-pr-status"), "Off");
        let user = o.dir.path().join("user").join("settings.json");
        assert!(read(&user).contains("\"status\": false"));
    }

    #[gpui_kit::test]
    fn per_repository_groups_lock_at_user_and_issue_and_pr_are_disabled(cx: &mut TestAppContext) {
        let o = open_proj(cx, repository);
        open_page(cx, &o);
        for id in ["user", "remotes", "issues", "pulls"] {
            assert!(present(cx, o.window, &format!("git-lock-{id}")), "{id}");
        }
        // Locked, the cards still show the first repository.
        assert!(present(cx, o.window, "git-remote-origin"));
        click(cx, o.window, "git-pick-folder-remotes");
        cx.run_until_parked();
        let scope = cx.update(|cx| o.shell.read(cx).general.scope.clone());
        assert_eq!(scope, GeneralScope::Folder(o.proj()));
        assert!(!present(cx, o.window, "git-lock-user"));
        assert!(present(cx, o.window, "git-unavailable-issues"));
        // Pull request creation is wired by `031`.
        assert!(!present(cx, o.window, "git-unavailable-pulls"));
        assert!(label(cx, o.window, "git-saved-as").contains("email = test@example.com"));
    }

    #[gpui_kit::test]
    fn the_user_email_is_set_and_removed_through_git(cx: &mut TestAppContext) {
        let o = open_proj(cx, repository);
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-0");
        cx.run_until_parked();
        assert!(present(cx, o.window, "general-dot-git-uemail"));
        let state = cx.update(|cx| o.shell.read(cx).git_page.email_field.clone().unwrap());
        assert_eq!(
            cx.update(|cx| state.read(cx).value().to_string()),
            "test@example.com"
        );

        let field = state.clone();
        with(cx, o.window, move |w, cx| {
            let handle = field.read(cx).focus_handle(cx);
            w.focus(&handle, cx);
            field.update(cx, |s, cx| s.set_value("you@work.example", w, cx));
        });
        press(cx, &o, "enter");
        trust(cx, &o);
        let proj = o.proj();
        assert_eq!(
            git(&proj, &["config", "--local", "user.email"]),
            "you@work.example"
        );

        click(cx, o.window, "git-uemail-remove");
        cx.run_until_parked();
        assert_eq!(try_git(&proj, &["config", "--local", "user.email"]), None);
        assert!(!present(cx, o.window, "general-dot-git-uemail"));
        assert!(!present(cx, o.window, "git-uemail-remove"));
    }

    #[gpui_kit::test]
    fn remotes_are_listed_masked_and_added_edited_and_deleted(cx: &mut TestAppContext) {
        let o = open_proj(cx, repository);
        open_page(cx, &o);
        click(cx, o.window, "general-scope-folder-0");
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "git-remote-origin-urls"),
            "fetch https://u:•••@example.com/g.git push same as fetch"
        );
        assert_eq!(label(cx, o.window, "git-remote-origin-note"), "default");
        assert_eq!(label(cx, o.window, "git-remote-upstream-note"), "read only");

        let proj = o.proj();
        click(cx, o.window, "git-remote-add");
        assert!(present(cx, o.window, "dialog-remote-name"));
        type_text(cx, &o, "deploy");
        click(cx, o.window, "dialog-remote-fetch");
        type_text(cx, &o, "https://example.com/a.git");
        press(cx, &o, "enter");
        trust(cx, &o);
        assert_eq!(
            git(&proj, &["remote", "get-url", "deploy"]),
            "https://example.com/a.git"
        );
        assert!(present(cx, o.window, "git-remote-deploy"));

        click(cx, o.window, "git-remote-deploy-edit");
        click(cx, o.window, "dialog-remote-push");
        type_text(cx, &o, "https://example.com/b.git");
        press(cx, &o, "enter");
        cx.run_until_parked();
        assert_eq!(
            git(&proj, &["remote", "get-url", "--push", "deploy"]),
            "https://example.com/b.git"
        );

        click(cx, o.window, "git-remote-deploy-delete");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        assert_eq!(try_git(&proj, &["remote", "get-url", "deploy"]), None);
        assert!(!present(cx, o.window, "git-remote-deploy"));
    }
}
