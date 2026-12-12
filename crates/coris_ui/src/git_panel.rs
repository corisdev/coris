//! The git panel in the Changes tab (`specs/004-git-panel`): one block per
//! repository with its commit field and change groups, and the ref panel
//! below them ([`crate::git_refs`]).
//!
//! The panel is a view over `coris_git::Repository`. Every git call runs on
//! the background executor through [`GitPanel::run`]; the result replaces
//! the block's status, or opens the error dialog and leaves the block as it
//! was. In Part A the repositories are [`SampleRepository`] instances over
//! the design's data.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use coris_git::{
    ChangeKind, ChangeView, FileChange, GitError, Group, RefEntry, RefKind, RepoStatus, Repository,
    Row,
};
use gpui_kit::assets::IconName;
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity, EventEmitter,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyBinding,
    ParentElement as _, Render, Role, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window, actions, div,
};

use crate::dialog::{self, Destructive, Failure};
use crate::sample;
use crate::sample_repo::SampleRepository;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, icon};

actions!(git_panel, [Commit]);

const CONTEXT: &str = "GitPanel";

/// Binds Ctrl+Enter in a commit field to [`Commit`].
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-enter", Commit, Some(CONTEXT))]);
}

/// A repository's index in the workspace's folders.
pub type RepoId = usize;

/// Resolve on a Merge Changes row: `005-git-graph` opens the 3-way view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenMerge {
    pub repo: RepoId,
    pub path: PathBuf,
}

/// A repository to show, in workspace folder order.
pub struct Source {
    pub name: String,
    pub repo: Arc<dyn Repository>,
    pub expanded: bool,
}

pub struct RepoBlock {
    pub id: RepoId,
    /// The folder name, with `-2`, `-3` … when folders share a name.
    pub name: String,
    pub repo: Arc<dyn Repository>,
    /// `None` until the first status arrives.
    pub status: Option<RepoStatus>,
    /// Refs of the panel's `ref_kind`.
    pub refs: Vec<RefEntry>,
    pub expanded: bool,
    /// The commit message, created when the block first expands.
    pub draft: Option<Entity<InputState>>,
    /// A git call is running; the block's actions wait for it.
    pub busy: bool,
    /// The last failure, shown in the error dialog.
    pub error: Option<GitError>,
}

pub struct GitPanel {
    pub repos: Vec<RepoBlock>,
    pub view: ChangeView,
    pub ref_kind: RefKind,
    pub ref_expanded: HashSet<RepoId>,
    /// The row that shows Open file (and Discard, in Changes).
    pub selected: Option<(RepoId, PathBuf, Group)>,
    /// Branches an agent created: drawn with the agent dot.
    pub agent_branches: HashSet<(RepoId, String)>,
    subscriptions: Vec<Subscription>,
}

impl EventEmitter<OpenMerge> for GitPanel {}

/// A git call of one block.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Op {
    Status,
    Stage(PathBuf),
    Unstage(PathBuf),
    StageAll,
    Discard(PathBuf),
    Commit(String),
    Sync,
}

/// What a finished call brings back: its own result, then the status and
/// refs read after it.
struct Outcome {
    result: Result<(), GitError>,
    status: Result<RepoStatus, GitError>,
    refs: Option<Vec<RefEntry>>,
}

impl Op {
    fn apply(&self, repo: &dyn Repository) -> Result<(), GitError> {
        match self {
            Op::Status => Ok(()),
            Op::Stage(path) => repo.stage(path),
            Op::Unstage(path) => repo.unstage(path),
            Op::StageAll => repo.stage_all(),
            Op::Discard(path) => repo.discard(path),
            Op::Commit(message) => repo.commit(message).map(drop),
            Op::Sync => repo.sync(),
        }
    }

    /// Sync moves branches, so the ref list is read again after it.
    fn reloads_refs(&self) -> bool {
        matches!(self, Op::Status | Op::Sync)
    }
}

impl GitPanel {
    pub fn new(sources: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let names = unique_names(sources.iter().map(|s| s.name.as_str()));
        let repos = sources
            .into_iter()
            .zip(names)
            .enumerate()
            .map(|(id, (source, name))| RepoBlock {
                id,
                name,
                repo: source.repo,
                status: None,
                refs: Vec::new(),
                expanded: source.expanded,
                draft: None,
                busy: false,
                error: None,
            })
            .collect::<Vec<_>>();
        let ref_expanded = (0..repos.len()).collect();
        let mut panel = Self {
            repos,
            view: ChangeView::default(),
            ref_kind: RefKind::Branch,
            ref_expanded,
            selected: None,
            agent_branches: HashSet::new(),
            subscriptions: Vec::new(),
        };
        for ix in 0..panel.repos.len() {
            if panel.repos[ix].expanded {
                panel.ensure_draft(ix, window, cx);
            }
            panel.run(ix, Op::Status, window, cx);
        }
        panel
    }

    /// The panel over the design's repositories (Part A).
    pub fn sample(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sources = sample::REPOS
            .iter()
            .map(|repo| Source {
                name: repo.name.to_owned(),
                repo: Arc::new(SampleRepository::new(repo)),
                expanded: repo.expanded,
            })
            .collect();
        let mut panel = Self::new(sources, window, cx);
        for (id, repo) in sample::REPOS.iter().enumerate() {
            for branch in repo.branches.iter().filter(|b| b.agent) {
                panel.agent_branches.insert((id, branch.name.to_owned()));
            }
        }
        let (repo, path) = sample::SELECTED_CHANGE;
        if let Some(id) = sample::REPOS.iter().position(|r| r.name == repo) {
            let change = sample::REPOS[id].changes.iter().find(|c| c.path == path);
            if let Some(change) = change {
                let change = FileChange::new(change.path, change.kind, change.staged);
                panel.selected = Some((id, change.path.clone(), coris_git::group(&change)));
            }
        }
        panel
    }

    /// Changed paths across repositories, a path in two groups counted once
    /// (the Changes tab's chip).
    pub fn changed_paths(&self) -> usize {
        self.repos
            .iter()
            .filter_map(|block| block.status.as_ref())
            .map(|status| {
                status
                    .changes
                    .iter()
                    .map(|c| &c.path)
                    .collect::<HashSet<_>>()
                    .len()
            })
            .sum()
    }

    /// Runs `op` for block `ix` in the background, unless a call is already
    /// running for it.
    fn run(&mut self, ix: usize, op: Op, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.repos.get_mut(ix) else {
            return;
        };
        if block.busy {
            return;
        }
        block.busy = true;
        block.error = None;
        cx.notify();
        let repo = block.repo.clone();
        let kind = self.ref_kind;
        let task_op = op.clone();
        let task = cx.background_executor().spawn(async move {
            let result = task_op.apply(&*repo);
            Outcome {
                result,
                status: repo.status(),
                refs: task_op
                    .reloads_refs()
                    .then(|| repo.refs(kind).unwrap_or_default()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = task.await;
            this.update_in(cx, |this, window, cx| {
                this.finish(ix, op, outcome, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn finish(
        &mut self,
        ix: usize,
        op: Op,
        outcome: Outcome,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let block = &mut self.repos[ix];
        block.busy = false;
        // A failed call leaves the files as they were, but the status read
        // after it is still the truth.
        if let Ok(status) = outcome.status.clone() {
            block.status = Some(status);
        }
        if let Some(refs) = outcome.refs {
            block.refs = refs;
        }
        let error = outcome.result.err().or_else(|| outcome.status.err());
        match error {
            None => {
                if matches!(op, Op::Commit(_))
                    && let Some(draft) = &block.draft
                {
                    draft.update(cx, |draft, cx| draft.set_value("", window, cx));
                }
            }
            Some(error) => {
                block.error = Some(error.clone());
                let branch = block
                    .status
                    .as_ref()
                    .map(|s| s.head.label().to_owned())
                    .unwrap_or_default();
                let report = failure(&op, &error, &branch, self.retry(ix, cx));
                dialog::failure(report, window, cx);
            }
        }
        cx.notify();
    }

    /// "Pull and retry" after a rejected push: Sync again.
    fn retry(&self, ix: usize, cx: &mut Context<Self>) -> dialog::Action {
        let this = cx.entity().downgrade();
        Rc::new(move |window, cx| {
            this.update(cx, |this, cx| this.run(ix, Op::Sync, window, cx))
                .ok();
        })
    }

    fn ensure_draft(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &mut self.repos[ix];
        if block.draft.is_some() {
            return;
        }
        let branch = block
            .status
            .as_ref()
            .map(|s| s.head.label().to_owned())
            .or_else(|| sample::REPOS.get(ix).map(|r| r.branch.to_owned()))
            .unwrap_or_default();
        let draft = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(format!("Message (Ctrl+Enter to commit on \"{branch}\")"))
        });
        // Inputs that take Ctrl+Enter themselves report it as a secondary Enter.
        self.subscriptions.push(cx.subscribe_in(
            &draft,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter {
                    secondary: true, ..
                } = event
                {
                    this.commit(ix, window, cx);
                }
            },
        ));
        block.draft = Some(draft);
    }

    fn toggle_repo(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.repos[ix].expanded = !self.repos[ix].expanded;
        if self.repos[ix].expanded {
            self.ensure_draft(ix, window, cx);
        }
        cx.notify();
    }

    fn set_view(&mut self, view: ChangeView, cx: &mut Context<Self>) {
        self.view = view;
        cx.notify();
    }

    pub(crate) fn set_ref_kind(
        &mut self,
        kind: RefKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ref_kind = kind;
        for block in &mut self.repos {
            block.refs.clear();
        }
        self.reload_refs(window, cx);
    }

    /// Reads the refs of the current kind for every block (Refresh).
    pub(crate) fn reload_refs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = self.ref_kind;
        for (ix, block) in self.repos.iter().enumerate() {
            let repo = block.repo.clone();
            let task = cx
                .background_executor()
                .spawn(async move { repo.refs(kind).unwrap_or_default() });
            cx.spawn_in(window, async move |this, cx| {
                let refs = task.await;
                this.update(cx, |this, cx| {
                    if this.ref_kind == kind {
                        this.repos[ix].refs = refs;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn toggle_ref_repo(&mut self, id: RepoId, cx: &mut Context<Self>) {
        if !self.ref_expanded.remove(&id) {
            self.ref_expanded.insert(id);
        }
        cx.notify();
    }

    fn select(&mut self, id: RepoId, path: PathBuf, group: Group, cx: &mut Context<Self>) {
        self.selected = Some((id, path, group));
        cx.notify();
    }

    fn discard(&mut self, ix: usize, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let name = file_name(&path);
        let this = cx.entity().downgrade();
        let on_confirm = Rc::new(move |window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.run(ix, Op::Discard(path.clone()), window, cx)
            })
            .ok();
        });
        dialog::destructive(
            Destructive {
                title: "Discard changes in 1 file?".into(),
                names: vec![name.into()],
                consequence: "goes back to the last commit. This can't be undone.".into(),
                confirm: "Discard 1 file".into(),
                on_confirm,
            },
            window,
            cx,
        );
    }

    /// The Commit button and Ctrl+Enter: commits the trimmed message when
    /// something is staged and nothing conflicts; an empty message focuses
    /// the field instead.
    fn commit(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let block = &self.repos[ix];
        let Some(status) = &block.status else {
            return;
        };
        if !coris_git::commit_action(status).enabled() {
            return;
        }
        let Some(draft) = block.draft.clone() else {
            return;
        };
        let message = draft.read(cx).value().trim().to_owned();
        if message.is_empty() {
            draft.update(cx, |draft, cx| draft.focus(window, cx));
            return;
        }
        self.run(ix, Op::Commit(message), window, cx);
    }

    fn on_commit(&mut self, _: &Commit, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.repos.iter().position(|block| {
            block
                .draft
                .as_ref()
                .is_some_and(|d| d.focus_handle(cx).is_focused(window))
        });
        if let Some(ix) = focused {
            self.commit(ix, window, cx);
        }
    }
}

/// The tooltip of a disabled Sync, or `None` when Sync can run.
pub fn sync_tooltip(status: &RepoStatus) -> Option<&'static str> {
    match &status.head {
        coris_git::Head::Detached { .. } => Some("Not on a branch"),
        coris_git::Head::Branch { upstream: None, .. } => Some("No upstream branch"),
        coris_git::Head::Branch { .. } => None,
    }
}

/// Folder names, the second and later of a shared name suffixed `-2`, `-3` ….
pub(crate) fn unique_names<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    names
        .map(|name| {
            let count = seen.iter().filter(|n| **n == name).count();
            seen.push(name);
            if count == 0 {
                name.to_owned()
            } else {
                format!("{name}-{}", count + 1)
            }
        })
        .collect()
}

/// The error dialog for a failed call: what failed, what to do next.
fn failure(op: &Op, error: &GitError, branch: &str, retry: dialog::Action) -> Failure {
    let details: SharedString = error.to_string().into();
    let rejected = matches!(op, Op::Sync)
        && matches!(error, GitError::Command(out) if out.contains("[rejected]"));
    let title = match op {
        _ if rejected => "Push was rejected",
        Op::Sync if *error == GitError::Conflict => "Sync stopped on conflicts",
        Op::Status => "Could not read the repository",
        Op::Stage(_) => "Stage failed",
        Op::Unstage(_) => "Unstage failed",
        Op::StageAll => "Stage all failed",
        Op::Discard(_) => "Discard failed",
        Op::Commit(_) => "Commit failed",
        Op::Sync => "Sync failed",
    };
    let message = match error {
        _ if rejected => {
            format!("The remote has commits that {branch} does not. Pull first, then push again.")
        }
        GitError::Conflict => "Resolve the files under Merge Changes, then commit.".to_owned(),
        GitError::GitMissing => {
            "Install git and make sure it is on PATH, then try again.".to_owned()
        }
        GitError::NothingToCommit => "Stage a change first, then commit.".to_owned(),
        _ => "Git stopped with the output below. Fix the cause, then try again.".to_owned(),
    };
    Failure {
        title: title.into(),
        message: message.into(),
        details,
        next: rejected.then(|| (SharedString::from("Pull and retry"), retry)),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// A path as element ids spell it: `/` on every platform.
pub(crate) fn path_id(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn group_slug(group: Group) -> &'static str {
    match group {
        Group::Merge => "merge",
        Group::Staged => "staged",
        Group::Unstaged => "changes",
    }
}

pub(crate) fn kind_color(kind: ChangeKind) -> u32 {
    match kind {
        ChangeKind::Added | ChangeKind::Untracked | ChangeKind::Renamed => theme::SUCCESS,
        ChangeKind::Modified | ChangeKind::Conflicted => theme::WARNING,
        ChangeKind::Deleted => theme::DANGER,
    }
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// A 22 px square button with an icon or a glyph, and its label as tooltip.
pub(crate) fn icon_button(
    element_id: ElementId,
    label: impl Into<SharedString>,
    content: impl IntoElement,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(element_id)
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .text_color(color(theme::MUTED))
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::BORDER_STRONG)))
        .role(Role::Button)
        .aria_label(label.clone())
        .child(content)
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}

fn small_icon(name: IconName, token: u32) -> impl IntoElement {
    icon(name, theme::ICON_SIZE_SMALL, token)
}

impl GitPanel {
    fn render_block(&self, ix: usize, first_toolbar: bool, cx: &mut Context<Self>) -> Div {
        let block = &self.repos[ix];
        let name = block.name.clone();
        let has_changes = block.status.as_ref().is_some_and(|s| s.dirty());
        let open = block.expanded && has_changes;
        let mut out = div()
            .flex()
            .flex_col()
            .child(self.render_header(ix, first_toolbar, cx));
        if open && let Some(status) = &block.status {
            out = out.child(self.render_commit(ix, status, cx));
            for row in coris_git::rows(&status.changes, self.view) {
                out = out.child(self.render_row(ix, &name, row, cx));
            }
        }
        out
    }

    fn render_header(
        &self,
        ix: usize,
        with_view: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let block = &self.repos[ix];
        let name = &block.name;
        let status = block.status.as_ref();
        let has_changes = status.is_some_and(|s| s.dirty());
        let arrow = if block.expanded && has_changes {
            "▾"
        } else {
            "▸"
        };
        let branch = status
            .map(|s| {
                let mark = if s.dirty() { "*" } else { "" };
                format!("{}{mark}", s.head.label())
            })
            .unwrap_or_default();
        let toggle =
            div()
                .id(id(format!("repo-toggle-{name}")))
                .min_w_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .cursor_pointer()
                .role(Role::Button)
                .aria_label(name.clone())
                .aria_expanded(block.expanded && has_changes)
                .child(
                    div()
                        .w(size(theme::SPACE_10))
                        .text_color(color(theme::MUTED))
                        .child(arrow),
                )
                .child(small_icon(IconName::BookMarked, theme::MUTED))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(Fonts::mono(cx))
                        .text_size(size(theme::TEXT_BRANCH))
                        .text_color(color(theme::MUTED))
                        .child(branch),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.toggle_repo(ix, window, cx)
                }))
                .test_support();
        let mut header = div()
            .id(id(format!("repo-{name}")))
            .h(size(theme::ROW_HEIGHT))
            .px(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .whitespace_nowrap()
            .child(toggle)
            .child(div().flex_1());
        match status {
            Some(status) if !status.dirty() => {
                header = header.child(
                    div()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("No changes"),
                );
            }
            Some(status) => {
                if with_view {
                    for (view, element, label, glyph) in [
                        (
                            ChangeView::List,
                            "view-list",
                            "View as list",
                            IconName::List,
                        ),
                        (
                            ChangeView::Tree,
                            "view-tree",
                            "View as tree",
                            IconName::ListTree,
                        ),
                    ] {
                        let token = if self.view == view {
                            theme::PRIMARY
                        } else {
                            theme::MUTED
                        };
                        header = header.child(
                            icon_button(element.into(), label, small_icon(glyph, token))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.set_view(view, cx)
                                }))
                                .test_support(),
                        );
                    }
                }
                let sync = icon_button(
                    id(format!("sync-{name}")),
                    sync_tooltip(status).unwrap_or("Sync"),
                    small_icon(IconName::RefreshCw, theme::MUTED),
                );
                let can_sync = status.head.can_sync();
                let sync = match sync_tooltip(status) {
                    None => sync.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.run(ix, Op::Sync, window, cx)
                    })),
                    Some(reason) => sync
                        .opacity(theme::DISABLED_OPACITY)
                        .cursor_default()
                        .aria_description(reason),
                };
                header = header
                    .child(sync.test_support().a11y_disabled(!can_sync))
                    .child(
                        icon_button(
                            id(format!("stage-all-{name}")),
                            "Stage all",
                            small_icon(IconName::Plus, theme::MUTED),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.run(ix, Op::StageAll, window, cx)
                        }))
                        .test_support(),
                    )
                    .child(
                        icon_button(
                            id(format!("more-{name}")),
                            "More",
                            small_icon(IconName::Ellipsis, theme::MUTED),
                        )
                        .test_support(),
                    );
            }
            None => {}
        }
        header.test_support()
    }

    fn render_commit(
        &self,
        ix: usize,
        status: &RepoStatus,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let block = &self.repos[ix];
        let name = &block.name;
        let action = coris_git::commit_action(status);
        let mut field = div()
            .id(id(format!("commit-field-{name}")))
            .h(size(theme::CONTROL_HEIGHT))
            .pl(size(theme::SPACE_8))
            .pr(size(theme::SPACE_6))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_6))
            .rounded(size(theme::RADIUS_CHIP))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::SUNKEN));
        if let Some(draft) = &block.draft {
            field = field.child(
                div().flex_1().min_w_0().child(
                    Input::new(draft)
                        .appearance(false)
                        .text_size(size(theme::TEXT_TAB)),
                ),
            );
        }
        let field = field
            .child(
                icon_button(
                    id(format!("commit-ai-{name}")),
                    "Ask the agent to write the message",
                    small_icon(IconName::Sparkle, theme::AGENT),
                )
                .test_support(),
            )
            .test_support();
        let button = div()
            .h(size(theme::FIELD_HEIGHT))
            .flex()
            .rounded(size(theme::RADIUS_CHIP))
            .overflow_hidden()
            .bg(color(theme::PRIMARY))
            .text_color(color(theme::PANEL))
            .text_size(size(theme::TEXT_TAB))
            .font_weight(FontWeight::MEDIUM)
            .when(!action.enabled(), |this| {
                this.opacity(theme::DISABLED_OPACITY)
            })
            .child(
                div()
                    .id(id(format!("commit-{name}")))
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(size(theme::SPACE_6))
                    .when(action.enabled(), |this| this.cursor_pointer())
                    .role(Role::Button)
                    .aria_label(action.label())
                    .child(small_icon(IconName::Check, theme::PANEL))
                    .child(action.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.commit(ix, window, cx)
                    }))
                    .test_support()
                    .a11y_disabled(!action.enabled()),
            )
            .child(
                div()
                    .id(id(format!("commit-more-{name}")))
                    .w(size(theme::FIELD_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_l_1()
                    .border_color(color(theme::PANEL))
                    .child("▾")
                    .tooltip(|window, cx| Tooltip::new("More commit actions").build(window, cx))
                    .test_support(),
            );
        div()
            .pt(size(theme::SPACE_4))
            .pr(size(theme::SPACE_8))
            .pb(size(theme::SPACE_6))
            .pl(size(theme::GIT_GROUP_INSET))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(field)
            .child(button)
    }

    fn render_row(&self, ix: usize, name: &str, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let compact = || {
            div()
                .h(size(theme::ROW_HEIGHT_COMPACT))
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .whitespace_nowrap()
        };
        match row {
            Row::GroupHeader { group, count } => {
                let title = if group == Group::Merge {
                    theme::WARNING
                } else {
                    theme::FOREGROUND_BRIGHT
                };
                compact()
                    .id(id(format!("group-{name}-{}", group_slug(group))))
                    .pl(size(theme::GIT_GROUP_INSET))
                    .role(Role::Heading)
                    .aria_label(format!("{} {count}", group.title()))
                    .child(div().text_color(color(theme::MUTED)).child("▾"))
                    .child(div().text_color(color(title)).child(group.title()))
                    .child(div().flex_1())
                    .child(
                        div()
                            .min_w(size(theme::BADGE_MIN_WIDTH))
                            .h(size(theme::BADGE_SIZE))
                            .px(size(theme::SPACE_5))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(color(theme::BORDER_STRONG))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .text_size(size(theme::TEXT_XS))
                            .child(count.to_string()),
                    )
                    .test_support()
                    .into_any_element()
            }
            Row::Dir { label, depth } => compact()
                .pl(size(inset(depth)))
                .text_color(color(theme::MUTED))
                .child("▾")
                .child(label)
                .into_any_element(),
            Row::File {
                change,
                group,
                depth,
                hint,
            } => self.render_file(ix, name, change, group, depth, hint, compact(), cx),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_file(
        &self,
        ix: usize,
        name: &str,
        change: FileChange,
        group: Group,
        depth: u8,
        hint: Option<String>,
        row: Div,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = change.path.clone();
        let path_text = path_id(&path);
        let file = file_name(&path);
        let token = kind_color(change.kind);
        let selected = self
            .selected
            .as_ref()
            .is_some_and(|(r, p, g)| *r == ix && *p == path && *g == group);
        let mut row = row
            .id(id(format!("file-{name}-{}-{path_text}", group_slug(group))))
            .pl(size(inset(depth)))
            .cursor_pointer()
            .role(Role::ListItem)
            .aria_label(file.clone())
            .aria_selected(selected)
            .when_some(hint.clone(), |this, hint| this.aria_description(hint))
            .when(selected, |this| this.bg(color(theme::SELECTED)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(token))
                    .child(file.clone()),
            )
            .when_some(hint, |this, hint| {
                this.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(hint),
                )
            })
            .child(div().flex_1());
        if selected {
            row = row.child(
                icon_button(
                    id(format!("open-{name}-{path_text}")),
                    "Open file",
                    small_icon(IconName::File, theme::MUTED),
                )
                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.stop_propagation()))
                .test_support(),
            );
            if group == Group::Unstaged {
                let target = path.clone();
                row = row.child(
                    icon_button(
                        id(format!("discard-{name}-{path_text}")),
                        "Discard changes",
                        small_icon(IconName::Undo2, theme::MUTED),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.discard(ix, target.clone(), window, cx);
                    }))
                    .test_support(),
                );
            }
        }
        let (element, label, glyph) = match group {
            Group::Unstaged => ("stage", format!("Stage {file}"), "+"),
            Group::Staged => ("unstage", format!("Unstage {file}"), "−"),
            Group::Merge => ("resolve", format!("Resolve {file}"), "↗"),
        };
        let target = path.clone();
        let action = icon_button(
            id(format!("{element}-{name}-{path_text}")),
            label,
            div().text_size(size(theme::TEXT_INPUT)).child(glyph),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            let path = target.clone();
            match group {
                Group::Unstaged => this.run(ix, Op::Stage(path), window, cx),
                Group::Staged => this.run(ix, Op::Unstage(path), window, cx),
                Group::Merge => cx.emit(OpenMerge { repo: ix, path }),
            }
        }))
        .test_support();
        row.child(action)
            .child(
                div()
                    .flex_shrink_0()
                    .w(size(theme::CHANGE_STATUS_WIDTH))
                    .flex()
                    .justify_end()
                    .text_color(color(token))
                    .child(coris_git::status_letter(change.kind).to_string()),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.select(ix, path.clone(), group, cx)
            }))
            .test_support()
            .into_any_element()
    }
}

/// Where a change row starts: depth 0 under its group, 1 under a directory.
fn inset(depth: u8) -> f32 {
    if depth == 0 {
        theme::CHANGE_ROW_INSET
    } else {
        theme::GIT_NESTED_INSET
    }
}

impl Render for GitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let first_toolbar = self
            .repos
            .iter()
            .position(|b| b.status.as_ref().is_some_and(|s| s.dirty()));
        let mut changes = div()
            .id("git-changes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .pt(size(theme::SPACE_4))
            .flex()
            .flex_col();
        for ix in 0..self.repos.len() {
            changes = changes.child(self.render_block(ix, first_toolbar == Some(ix), cx));
        }
        div()
            .id("changes-view")
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::on_commit))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(changes.test_support())
            .child(crate::git_refs::render(self, cx))
            .test_support()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use coris_git::Head;
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Pixels, TestAppContext, WindowHandle, px};

    use super::*;

    pub(crate) type Opened = (WindowHandle<Root>, Entity<GitPanel>);

    /// Opens the panel alone, as wide as the right sidebar.
    fn open_with(
        cx: &mut TestAppContext,
        build: impl FnOnce(&mut Window, &mut Context<GitPanel>) -> GitPanel + 'static,
    ) -> Opened {
        crate::tests::setup(cx);
        let mut panel = None;
        let window = cx.open_window(
            gpui_kit::size(px(theme::RIGHT_SIDEBAR_WIDTH), px(theme::WINDOW_HEIGHT)),
            |window, cx| {
                let view = cx.new(|cx| build(window, cx));
                panel = Some(view.clone());
                Root::new(view, window, cx)
            },
        );
        cx.run_until_parked();
        (window, panel.expect("the window ran its builder"))
    }

    pub(crate) fn open_sample(cx: &mut TestAppContext) -> Opened {
        open_with(cx, GitPanel::sample)
    }

    fn open_repo(cx: &mut TestAppContext, name: &str, repo: Arc<SampleRepository>) -> Opened {
        let name = name.to_owned();
        open_with(cx, move |window, cx| {
            GitPanel::new(
                vec![Source {
                    name,
                    repo,
                    expanded: true,
                }],
                window,
                cx,
            )
        })
    }

    fn status(head: Head, changes: Vec<FileChange>) -> Arc<SampleRepository> {
        Arc::new(SampleRepository::from_status(RepoStatus { head, changes }))
    }

    fn branch(upstream: Option<&str>) -> Head {
        Head::Branch {
            name: "topic".into(),
            upstream: upstream.map(str::to_owned),
        }
    }

    /// Renders a frame, then runs `f` in the window.
    pub(crate) fn with<R>(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        })
        .unwrap()
    }

    /// Clicks, lets the git call finish, and renders the result.
    pub(crate) fn click(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) {
        let id = id.to_owned();
        with(cx, window, |window, cx| window.click(id, cx));
        cx.run_until_parked();
    }

    pub(crate) fn present(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> bool {
        let id = id.to_owned();
        with(cx, window, |window, _| window.try_find(id).is_some())
    }

    fn height(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> Pixels {
        let id = id.to_owned();
        with(cx, window, |window, _| window.find(id).bounds().size.height)
    }

    pub(crate) fn label(cx: &mut TestAppContext, window: WindowHandle<Root>, id: &str) -> String {
        let id = id.to_owned();
        with(cx, window, |window, _| {
            window.find(id).label().unwrap_or_default().to_owned()
        })
    }

    fn draft(cx: &mut TestAppContext, panel: &Entity<GitPanel>, ix: usize) -> Entity<InputState> {
        cx.update(|cx| {
            panel.read(cx).repos[ix]
                .draft
                .clone()
                .expect("the block is open")
        })
    }

    fn type_message(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        draft: &Entity<InputState>,
        text: &str,
    ) {
        let draft = draft.clone();
        let text = text.to_owned();
        with(cx, window, move |window, cx| {
            draft.update(cx, |draft, cx| draft.set_value(text, window, cx))
        });
    }

    #[gpui_kit::test]
    fn parts_have_the_designed_sizes(cx: &mut TestAppContext) {
        let (window, _) = crate::tests::open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        with(cx, window, |window, cx| {
            window.click("right-tab-Changes", cx)
        });
        cx.run_until_parked();
        assert_eq!(height(cx, window, "repo-api"), px(theme::ROW_HEIGHT));
        assert_eq!(
            height(cx, window, "group-api-staged"),
            px(theme::ROW_HEIGHT_COMPACT)
        );
        assert_eq!(
            height(cx, window, "file-api-changes-src/models.rs"),
            px(theme::ROW_HEIGHT_COMPACT)
        );
        assert_eq!(
            height(cx, window, "commit-field-api"),
            px(theme::CONTROL_HEIGHT)
        );
        assert_eq!(height(cx, window, "commit-api"), px(theme::FIELD_HEIGHT));
        assert_eq!(height(cx, window, "git-refs"), px(theme::REF_PANEL_HEIGHT));
        for kind in ["Branch", "Remote", "Stash", "Tag"] {
            let id = format!("ref-tab-{kind}");
            let size = with(cx, window, |window, _| window.find(id).bounds().size);
            assert_eq!(size.height, px(theme::REF_TAB_SIZE));
            assert_eq!(size.width, px(theme::REF_TAB_SIZE));
        }
    }

    #[gpui_kit::test]
    fn blocks_collapse_and_empty_repositories_say_so(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        assert_eq!(cx.update(|cx| panel.read(cx).changed_paths()), 7);
        assert!(present(cx, window, "file-api-changes-src/models.rs"));
        click(cx, window, "repo-toggle-api");
        assert!(!present(cx, window, "file-api-changes-src/models.rs"));
        assert!(!present(cx, window, "commit-field-api"));
        click(cx, window, "repo-toggle-api");
        assert!(present(cx, window, "file-api-changes-src/models.rs"));

        // web starts closed, as in the design.
        assert!(!present(cx, window, "commit-field-web"));
        click(cx, window, "repo-toggle-web");
        assert!(present(
            cx,
            window,
            "file-web-changes-src/cart/total.test.ts"
        ));

        // infra has no changes: no toolbar, and opening it shows nothing.
        assert!(!present(cx, window, "stage-all-infra"));
        click(cx, window, "repo-toggle-infra");
        assert!(!present(cx, window, "commit-field-infra"));
        assert!(!present(cx, window, "group-infra-changes"));
    }

    #[gpui_kit::test]
    fn a_failed_call_opens_the_error_dialog_and_changes_nothing(cx: &mut TestAppContext) {
        let repo = Arc::new(SampleRepository::new(&sample::REPOS[0]));
        let (window, panel) = open_repo(cx, "api", repo.clone());
        let draft = draft(cx, &panel, 0);
        type_message(cx, window, &draft, "Refund orders");
        repo.set_failing(true);

        click(cx, window, "stage-api-tests/refund.rs");
        assert!(present(cx, window, "dialog"));
        assert!(present(cx, window, "dialog-details"));
        assert!(cx.update(|cx| panel.read(cx).repos[0].error.is_some()));

        click(cx, window, "dialog-cancel");
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, "file-api-changes-tests/refund.rs"));
        assert!(!present(cx, window, "file-api-staged-tests/refund.rs"));
        assert_eq!(cx.update(|cx| draft.read(cx).value()), "Refund orders");
    }

    #[gpui_kit::test]
    fn sync_is_disabled_without_an_upstream(cx: &mut TestAppContext) {
        let change = || vec![FileChange::new("a.rs", ChangeKind::Modified, false)];
        let local = status(branch(None), change());
        let (window, _) = open_repo(cx, "x", local.clone());
        let sync = with(cx, window, |window, _| window.find("sync-x"));
        assert_eq!(sync.disabled(), Some(true));
        assert_eq!(sync.description(), Some("No upstream branch"));
        click(cx, window, "sync-x");
        assert_eq!(local.sync_count(), 0);
        assert!(!present(cx, window, "dialog"));

        let detached = status(
            Head::Detached {
                short_id: "abc1234".into(),
            },
            change(),
        );
        let (window, _) = open_repo(cx, "y", detached.clone());
        let sync = with(cx, window, |window, _| window.find("sync-y"));
        assert_eq!(sync.disabled(), Some(true));
        assert_eq!(sync.description(), Some("Not on a branch"));
        assert_eq!(label(cx, window, "repo-toggle-y"), "y");

        let tracking = status(branch(Some("origin/topic")), change());
        let (window, _) = open_repo(cx, "z", tracking.clone());
        click(cx, window, "sync-z");
        assert_eq!(tracking.sync_count(), 1);
    }

    #[gpui_kit::test]
    fn stage_and_unstage_move_files_between_groups(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 2");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 3");
        assert_eq!(
            label(cx, window, "stage-api-src/models.rs"),
            "Stage models.rs"
        );

        click(cx, window, "stage-api-src/models.rs");
        assert!(present(cx, window, "file-api-staged-src/models.rs"));
        assert!(!present(cx, window, "file-api-changes-src/models.rs"));
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 3");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 2");

        click(cx, window, "unstage-api-src/models.rs");
        assert!(present(cx, window, "file-api-changes-src/models.rs"));
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 2");

        click(cx, window, "stage-all-api");
        assert_eq!(label(cx, window, "group-api-changes"), "Changes 0");
        assert_eq!(label(cx, window, "group-api-staged"), "Staged Changes 5");
        assert_eq!(label(cx, window, "group-api-merge"), "Merge Changes 1");
        assert!(present(cx, window, "file-api-merge-src/routes/mod.rs"));
    }

    #[gpui_kit::test]
    fn a_file_staged_and_modified_again_is_in_both_groups(cx: &mut TestAppContext) {
        let repo = status(
            branch(None),
            vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("a.rs", ChangeKind::Modified, false),
            ],
        );
        let (window, panel) = open_repo(cx, "x", repo);
        assert!(present(cx, window, "file-x-staged-a.rs"));
        assert!(present(cx, window, "file-x-changes-a.rs"));
        assert_eq!(cx.update(|cx| panel.read(cx).changed_paths()), 1);
    }

    #[gpui_kit::test]
    fn resolve_asks_for_the_merge_view(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let events = Rc::new(RefCell::new(Vec::new()));
        let seen = events.clone();
        cx.update(|cx| {
            cx.subscribe(&panel, move |_, event: &OpenMerge, _| {
                seen.borrow_mut().push(event.clone())
            })
            .detach()
        });
        click(cx, window, "resolve-api-src/routes/mod.rs");
        assert_eq!(
            *events.borrow(),
            vec![OpenMerge {
                repo: 0,
                path: "src/routes/mod.rs".into()
            }]
        );
    }

    #[gpui_kit::test]
    fn discard_asks_first_and_cancel_is_the_default(cx: &mut TestAppContext) {
        let (window, _) = open_sample(cx);
        let row = "file-api-changes-src/models.rs";
        assert_eq!(with(cx, window, |w, _| w.find(row).selected()), Some(true));

        click(cx, window, "discard-api-src/models.rs");
        let cancel = with(cx, window, |w, _| w.find("dialog-cancel"));
        assert_eq!(cancel.focused(), Some(true));
        with(cx, window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, row));

        click(cx, window, "discard-api-src/models.rs");
        click(cx, window, "dialog-cancel");
        assert!(!present(cx, window, "dialog"));
        assert!(present(cx, window, row));

        click(cx, window, "discard-api-src/models.rs");
        click(cx, window, "dialog-confirm");
        assert!(!present(cx, window, row));

        // Rows in Staged Changes and Merge Changes have no Discard.
        click(cx, window, "file-api-staged-src/routes/orders.rs");
        assert!(present(cx, window, "open-api-src/routes/orders.rs"));
        assert!(!present(cx, window, "discard-api-src/routes/orders.rs"));
        click(cx, window, "file-api-merge-src/routes/mod.rs");
        assert!(present(cx, window, "open-api-src/routes/mod.rs"));
        assert!(!present(cx, window, "discard-api-src/routes/mod.rs"));
    }

    #[gpui_kit::test]
    fn the_commit_button_follows_staging_and_conflicts(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let button = with(cx, window, |w, _| w.find("commit-api"));
        assert_eq!(button.label(), Some("Resolve conflicts first"));
        assert_eq!(button.disabled(), Some(true));

        let repo = status(
            branch(None),
            vec![
                FileChange::new("a.rs", ChangeKind::Modified, true),
                FileChange::new("b.rs", ChangeKind::Added, true),
            ],
        );
        let (window, panel_x) = open_repo(cx, "x", repo);
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Commit 2 staged"));
        assert_ne!(button.disabled(), Some(true));

        click(cx, window, "unstage-x-a.rs");
        click(cx, window, "unstage-x-b.rs");
        let button = with(cx, window, |w, _| w.find("commit-x"));
        assert_eq!(button.label(), Some("Commit"));
        assert_eq!(button.disabled(), Some(true));
        let draft = draft(cx, &panel_x, 0);
        type_message(cx, window, &draft, "Nothing");
        click(cx, window, "commit-x");
        assert_eq!(label(cx, window, "group-x-changes"), "Changes 2");
        assert_eq!(cx.update(|cx| draft.read(cx).value()), "Nothing");
        drop(panel);
    }

    #[gpui_kit::test]
    fn committing_clears_the_staged_group_and_the_message(cx: &mut TestAppContext) {
        let staged = || {
            status(
                branch(None),
                vec![
                    FileChange::new("a.rs", ChangeKind::Modified, true),
                    FileChange::new("b.rs", ChangeKind::Modified, false),
                ],
            )
        };
        let (window, panel) = open_repo(cx, "x", staged());
        let draft_x = draft(cx, &panel, 0);
        type_message(cx, window, &draft_x, "  Fix totals  ");
        click(cx, window, "commit-x");
        assert!(!present(cx, window, "group-x-staged"));
        assert!(present(cx, window, "file-x-changes-b.rs"));
        assert_eq!(cx.update(|cx| draft_x.read(cx).value()), "");

        // Ctrl+Enter in the field does the same.
        let (window, panel) = open_repo(cx, "y", staged());
        let draft_y = draft(cx, &panel, 0);
        type_message(cx, window, &draft_y, "Fix totals");
        with(cx, window, |window, cx| {
            draft_y.update(cx, |draft, cx| draft.focus(window, cx));
        });
        with(cx, window, |window, cx| window.press("ctrl-enter", cx));
        cx.run_until_parked();
        assert!(!present(cx, window, "group-y-staged"));
        assert_eq!(cx.update(|cx| draft_y.read(cx).value()), "");

        // An empty message commits nothing and focuses the field.
        let (window, panel) = open_repo(cx, "z", staged());
        let draft_z = draft(cx, &panel, 0);
        click(cx, window, "commit-z");
        assert!(present(cx, window, "group-z-staged"));
        let focused = with(cx, window, |window, cx| {
            draft_z.focus_handle(cx).is_focused(window)
        });
        assert!(focused);
    }

    #[gpui_kit::test]
    fn list_and_tree_views(cx: &mut TestAppContext) {
        let (window, panel) = open_sample(cx);
        let hint = |cx: &mut TestAppContext| {
            with(cx, window, |w, _| {
                w.find("file-api-staged-src/routes/orders.rs")
                    .description()
                    .map(str::to_owned)
            })
        };
        // Tree: the directory is a row of its own, files carry no hint.
        assert_eq!(cx.update(|cx| panel.read(cx).view), ChangeView::Tree);
        assert_eq!(hint(cx), None);
        click(cx, window, "view-list");
        assert_eq!(cx.update(|cx| panel.read(cx).view), ChangeView::List);
        assert_eq!(hint(cx).as_deref(), Some("src / routes"));
        click(cx, window, "view-tree");
        assert_eq!(hint(cx), None);
    }

    #[test]
    fn shared_folder_names_get_a_suffix() {
        let names = unique_names(["api", "web", "api", "api"].into_iter());
        assert_eq!(names, ["api", "web", "api-2", "api-3"]);
    }

    #[test]
    fn sync_tooltips_name_the_reason() {
        let with_head = |head| RepoStatus {
            head,
            changes: Vec::new(),
        };
        assert_eq!(
            sync_tooltip(&with_head(branch(None))),
            Some("No upstream branch")
        );
        assert_eq!(
            sync_tooltip(&with_head(Head::Detached {
                short_id: "abc1234".into()
            })),
            Some("Not on a branch")
        );
        assert_eq!(sync_tooltip(&with_head(branch(Some("origin/topic")))), None);
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    fn report(op: Op, error: GitError) -> Failure {
        failure(&op, &error, "agent/refund", Rc::new(|_, _| {}))
    }

    #[test]
    fn a_rejected_push_offers_pull_and_retry() {
        let rejected = GitError::Command(
            "! [rejected]  agent/refund -> agent/refund (non-fast-forward)".into(),
        );
        let f = report(Op::Sync, rejected);
        assert_eq!(f.title, "Push was rejected");
        assert!(f.message.contains("agent/refund"));
        assert_eq!(
            f.next.map(|(label, _)| label),
            Some("Pull and retry".into())
        );
    }

    #[test]
    fn other_failures_name_the_call_and_keep_the_output() {
        let f = report(
            Op::Commit("x".into()),
            GitError::Command("hook said no".into()),
        );
        assert_eq!(f.title, "Commit failed");
        assert_eq!(f.details, "hook said no");
        assert!(f.next.is_none());
        assert_eq!(
            report(Op::Sync, GitError::Conflict).title,
            "Sync stopped on conflicts"
        );
    }
}
