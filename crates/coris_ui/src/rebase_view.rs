//! The Interactive Rebase tab (`specs/025-interactive-rebase`): the commits
//! a rebase onto a commit would replay, newest first, each with an action,
//! reordered by keyboard or drag, and the stop of a rebase in progress.
//!
//! The rules (cycle, groups, messages, what blocks Start) are
//! `coris_git::RebaseTodo`'s. [`RebaseScreen`] keeps the selection and the
//! message fields, draws, and runs Start, Continue and Abort through the git
//! panel, which owns the trust check and the busy state.

use std::collections::HashMap;
use std::sync::Arc;

use coris_git::{
    ChangeKind, CommitId, GitError, PlannedCommit, RebaseAction, RebaseOutcome, RebasePlan,
    RebaseProgress, RebaseTodo, Repository, StopReason,
};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
};

use crate::git_panel::{GitPanel, RebaseFinished, RebaseOp, RepoId};
use crate::graph_view::short_age;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};

/// The key context of the tab.
pub const CONTEXT: &str = "InteractiveRebase";

/// What the tab asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseScreenEvent {
    /// Drop the tab: aborted, or closed before Start.
    Close,
    /// The rebase finished: drop the tab and show the graph.
    Done,
}

/// Where the rebase is. "Running" is the git panel's busy state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Stopped(RebaseProgress),
}

/// A row being dragged by its grip.
#[derive(Debug, Clone)]
pub struct DraggedRebaseRow {
    pub index: usize,
    pub label: SharedString,
}

impl Render for DraggedRebaseRow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(size(theme::SPACE_10))
            .py(size(theme::SPACE_4))
            .rounded(size(theme::RADIUS_CHIP))
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::PRIMARY))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .text_size(theme::text(theme::TEXT_SM))
            .child(self.label.clone())
    }
}

struct MessageField {
    input: Entity<TextareaState>,
    _changes: Subscription,
}

pub struct RebaseScreen {
    pub repo: RepoId,
    /// `None` when opened on a rebase already in progress.
    pub plan: Option<RebasePlan>,
    pub todo: Option<RebaseTodo>,
    pub selected: usize,
    pub stage: Stage,
    /// Message fields by the commit (index into the plan) heading their group.
    message_inputs: HashMap<usize, MessageField>,
    pub error: Option<SharedString>,
    git: Entity<GitPanel>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RebaseScreenEvent> for RebaseScreen {}

impl RebaseScreen {
    /// A screen on `repo`: preparing `plan`, or, with no plan, showing the
    /// rebase in progress.
    pub fn new(
        repo: RepoId,
        plan: Option<RebasePlan>,
        git: Entity<GitPanel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&git, |_, _, cx| cx.notify()),
            cx.subscribe(&git, |this, _, event: &RebaseFinished, cx| {
                this.finished(event, cx)
            }),
        ];
        let todo = plan.as_ref().map(RebaseTodo::new);
        let mut screen = Self {
            repo,
            plan,
            selected: todo.as_ref().map_or(0, newest),
            todo,
            stage: Stage::Preparing,
            message_inputs: HashMap::new(),
            error: None,
            git,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        if screen.plan.is_none()
            && let Some(progress) = screen.status_progress(cx)
        {
            screen.stage = Stage::Stopped(progress);
        }
        screen
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    fn source(&self, cx: &App) -> Option<Arc<dyn Repository>> {
        self.git
            .read(cx)
            .repos
            .get(self.repo)
            .map(|b| b.repo.clone())
    }

    fn status_progress(&self, cx: &App) -> Option<RebaseProgress> {
        self.git
            .read(cx)
            .repos
            .get(self.repo)?
            .status
            .as_ref()?
            .rebase
            .clone()
    }

    /// A git call of this repository is running.
    pub fn running(&self, cx: &App) -> bool {
        self.git
            .read(cx)
            .repos
            .get(self.repo)
            .is_some_and(|b| b.busy)
    }

    /// Staged or unstaged changes to tracked files (untracked files are fine).
    fn dirty(&self, cx: &App) -> bool {
        self.git
            .read(cx)
            .repos
            .get(self.repo)
            .and_then(|b| b.status.as_ref())
            .is_some_and(|s| s.changes.iter().any(|c| c.kind != ChangeKind::Untracked))
    }

    /// Conflicted files left in the index.
    fn conflicts(&self, cx: &App) -> usize {
        let Some(status) = self
            .git
            .read(cx)
            .repos
            .get(self.repo)
            .and_then(|b| b.status.as_ref())
        else {
            return 0;
        };
        let mut paths: Vec<_> = status
            .changes
            .iter()
            .filter(|c| c.kind == ChangeKind::Conflicted)
            .map(|c| c.path.clone())
            .collect();
        paths.dedup();
        paths.len()
    }

    /// Why Start cannot run now, if it cannot.
    pub fn blocker(&self, cx: &App) -> Option<String> {
        let (plan, todo) = (self.plan.as_ref()?, self.todo.as_ref()?);
        if plan.commits.is_empty() {
            return Some("Nothing to rebase: the branch already sits on this commit.".into());
        }
        if let Some(problem) = todo.problem(plan) {
            return Some(problem.text());
        }
        if self.dirty(cx) {
            return Some("Commit or stash your changes first.".into());
        }
        None
    }

    fn can_start(&self, cx: &App) -> bool {
        self.stage == Stage::Preparing
            && self.plan.is_some()
            && !self.running(cx)
            && self.blocker(cx).is_none()
    }

    fn can_continue(&self, cx: &App) -> bool {
        matches!(self.stage, Stage::Stopped(_)) && !self.running(cx) && self.conflicts(cx) == 0
    }

    // ── Editing the list ────────────────────────────────────────────

    fn editable(&self, cx: &App) -> bool {
        self.stage == Stage::Preparing && self.todo.is_some() && !self.running(cx)
    }

    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut RebaseTodo, &mut usize)) {
        if !self.editable(cx) {
            return;
        }
        let mut selected = self.selected;
        if let Some(todo) = self.todo.as_mut() {
            change(todo, &mut selected);
            self.selected = selected.min(todo.len().saturating_sub(1));
        }
        self.error = None;
        cx.notify();
    }

    pub fn cycle(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit(cx, |todo, selected| {
            todo.cycle(i);
            *selected = i;
        });
    }

    pub fn set_action(&mut self, action: RebaseAction, cx: &mut Context<Self>) {
        self.edit(cx, |todo, selected| todo.set_action(*selected, action));
    }

    pub fn move_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        self.edit(cx, |todo, selected| *selected = todo.move_to(from, to));
    }

    pub fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        let len = self.todo.as_ref().map_or(0, RebaseTodo::len);
        if len > 0 {
            self.selected = i.min(len - 1);
            cx.notify();
        }
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        self.edit(cx, |todo, selected| {
            todo.reset(&plan);
            *selected = newest(todo);
        });
    }

    // ── Start, Continue, Abort ──────────────────────────────────────

    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start(cx) {
            return;
        }
        let (Some(plan), Some(todo)) = (self.plan.clone(), self.todo.clone()) else {
            return;
        };
        self.error = None;
        self.run(RebaseOp::Start(Box::new(plan), todo), window, cx);
    }

    pub fn continue_rebase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_continue(cx) {
            self.error = None;
            self.run(RebaseOp::Continue, window, cx);
        }
    }

    /// Before Start: closes the tab. Stopped: `git rebase --abort`.
    pub fn abort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running(cx) {
            return;
        }
        match self.stage {
            Stage::Preparing => cx.emit(RebaseScreenEvent::Close),
            Stage::Stopped(_) => self.run(RebaseOp::Abort, window, cx),
        }
    }

    fn run(&mut self, op: RebaseOp, window: &mut Window, cx: &mut Context<Self>) {
        let repo = self.repo;
        self.git
            .update(cx, |git, cx| git.run_rebase(repo, op, window, cx));
        cx.notify();
    }

    /// The git panel finished a rebase call of this repository.
    fn finished(&mut self, event: &RebaseFinished, cx: &mut Context<Self>) {
        if event.repo != self.repo {
            return;
        }
        match &event.result {
            Ok(RebaseOutcome::Done) => cx.emit(RebaseScreenEvent::Done),
            Ok(RebaseOutcome::Stopped(progress)) => {
                self.stage = Stage::Stopped(progress.clone());
                self.message_inputs.clear();
            }
            Err(GitError::HeadMoved) => {
                self.error = Some("The branch moved; the list was read again.".into());
                self.reload_plan(cx);
            }
            Err(error) => {
                self.error = Some(error.to_string().into());
                if let Some(progress) = self.status_progress(cx) {
                    let keep = match (&self.stage, &progress.reason) {
                        (Stage::Stopped(old), _) if old.step == progress.step => old.clone(),
                        _ => progress,
                    };
                    self.stage = Stage::Stopped(keep);
                }
            }
        }
        cx.notify();
    }

    /// Reads the plan again onto the same base (`HeadMoved`).
    fn reload_plan(&mut self, cx: &mut Context<Self>) {
        let (Some(source), Some(onto)) = (
            self.source(cx),
            self.plan.as_ref().map(|p| p.onto.id.clone()),
        ) else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { source.rebase_plan(&onto) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(plan) => {
                        let todo = RebaseTodo::new(&plan);
                        this.selected = newest(&todo);
                        this.todo = Some(todo);
                        this.plan = Some(plan);
                        this.stage = Stage::Preparing;
                        this.message_inputs.clear();
                    }
                    Err(error) => this.error = Some(error.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    // ── Keys ────────────────────────────────────────────────────────

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        match key {
            "enter" if mods.control || mods.platform => {
                match self.stage {
                    Stage::Preparing => self.start(window, cx),
                    Stage::Stopped(_) => self.continue_rebase(window, cx),
                }
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.abort(window, cx);
                cx.stop_propagation();
                return;
            }
            _ => {}
        }
        // The rest only while the list itself has focus, not a message field.
        if !self.focus.is_focused(window) || mods.control || mods.platform {
            return;
        }
        // The rows are drawn newest first: up on the screen is later in the
        // todo.
        match key {
            "up" if mods.alt => {
                let at = self.selected;
                self.edit(cx, |todo, selected| *selected = todo.move_down(at));
            }
            "down" if mods.alt => {
                let at = self.selected;
                self.edit(cx, |todo, selected| *selected = todo.move_up(at));
            }
            "up" => self.select(self.selected + 1, cx),
            "down" => self.select(self.selected.saturating_sub(1), cx),
            _ => {
                let mut chars = key.chars();
                let action = match (chars.next(), chars.next()) {
                    (Some(c), None) if !mods.alt => RebaseAction::from_key(c),
                    _ => None,
                };
                match action {
                    Some(action) => self.set_action(action, cx),
                    None => return,
                }
            }
        }
        cx.stop_propagation();
    }

    // ── Message fields ──────────────────────────────────────────────

    /// One field per group that needs a message, holding the todo's text.
    fn sync_messages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(plan), Some(todo)) = (self.plan.as_ref(), self.todo.as_ref()) else {
            self.message_inputs.clear();
            return;
        };
        if self.stage != Stage::Preparing {
            return;
        }
        let wanted: Vec<(usize, String)> = todo
            .groups()
            .into_iter()
            .filter(|g| todo.needs_message(g.head))
            .map(|g| (todo.entries()[g.head].commit, todo.message(g.head, plan)))
            .collect();
        self.message_inputs
            .retain(|commit, _| wanted.iter().any(|(c, _)| c == commit));
        for (commit, text) in wanted {
            match self.message_inputs.get(&commit) {
                Some(field) => {
                    if field.input.read(cx).value().as_ref() != text {
                        field
                            .input
                            .update(cx, |input, cx| input.set_value(text, window, cx));
                    }
                }
                None => {
                    let input = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .auto_grow(2, 8)
                            .default_value(text)
                    });
                    let changes = cx.subscribe_in(
                        &input,
                        window,
                        move |this, input, event: &InputEvent, _, cx| {
                            if matches!(event, InputEvent::Change) {
                                let value = input.read(cx).value().to_string();
                                if let Some(todo) = this.todo.as_mut()
                                    && let Some(head) =
                                        todo.entries().iter().position(|e| e.commit == commit)
                                {
                                    todo.set_message(head, value);
                                    cx.notify();
                                }
                            }
                        },
                    );
                    self.message_inputs.insert(
                        commit,
                        MessageField {
                            input,
                            _changes: changes,
                        },
                    );
                }
            }
        }
    }
}

// ── Drawing ─────────────────────────────────────────────────────────

/// The row drawn first: the last of the todo.
fn newest(todo: &RebaseTodo) -> usize {
    todo.len().saturating_sub(1)
}

fn action_color(action: RebaseAction) -> u32 {
    match action {
        RebaseAction::Pick => theme::REBASE_PICK,
        RebaseAction::Reword => theme::REBASE_REWORD,
        RebaseAction::Edit => theme::REBASE_EDIT,
        RebaseAction::Squash | RebaseAction::Fixup => theme::REBASE_MELD,
        RebaseAction::Drop => theme::REBASE_DROP,
    }
}

fn id(name: impl Into<String>) -> ElementId {
    ElementId::Name(name.into().into())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn age(time: i64) -> String {
    let age = short_age(time, now());
    if age == "now" || age == "yesterday" {
        age
    } else {
        format!("{age} ago")
    }
}

/// The FR-002 notice: who already has these commits.
pub fn published_text(plan: &RebasePlan) -> Option<String> {
    if plan.published_on.is_empty() {
        return None;
    }
    if let (Some(upstream), Some(name)) = (&plan.upstream, &plan.head_name)
        && plan.published_on.contains(upstream)
    {
        let not_yet = if plan.ahead > 0 {
            format!(" (\u{2191}{} not yet)", plan.ahead)
        } else {
            String::new()
        };
        return Some(format!(
            "{name} is pushed{not_yet}. After this rebase it needs a force push with lease."
        ));
    }
    let count = plan.commits.iter().filter(|c| c.published).count();
    let verb = if count == 1 { "is" } else { "are" };
    Some(format!(
        "{count} of these commits {verb} on {}. Rewriting them means a force push with lease there.",
        plan.published_on.join(", ")
    ))
}

/// The line under the header while stopped.
pub fn stop_text(progress: &RebaseProgress, conflicts: usize) -> (String, String) {
    let at = progress
        .stopped_at
        .as_ref()
        .map(|c| format!("Stopped at {} {}", c.short_id, c.summary))
        .unwrap_or_else(|| "Stopped".to_owned());
    let head = format!("{at} \u{b7} {}/{}", progress.step, progress.total);
    let reason = match &progress.reason {
        StopReason::Conflict => format!(
            "Conflicts in {conflicts} file{}. Resolve them in the Changes tab, stage them, then \
             Continue.",
            if conflicts == 1 { "" } else { "s" }
        ),
        StopReason::Edit => "Stopped to amend. Change and stage files, then Continue.".to_owned(),
        StopReason::Message(out) if !out.is_empty() => {
            format!("The message could not be set: {out}. Continue keeps the old message.")
        }
        StopReason::Message(_) => {
            "The message could not be set. Continue keeps the old message.".to_owned()
        }
        StopReason::Other(out) if !out.is_empty() => out.clone(),
        StopReason::Other(_) => "git stopped here.".to_owned(),
    };
    (head, reason)
}

fn notice(name: &str, glyph: Codicon, tint: u32, text: impl Into<SharedString>) -> AnyElement {
    let text: SharedString = text.into();
    div()
        .id(id(name))
        .mt(size(theme::SPACE_14))
        .mx(size(theme::SPACE_4))
        .min_h(size(theme::REBASE_NOTICE_HEIGHT))
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::REBASE_NOTICE))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .text_size(theme::text(theme::TEXT_TAB))
        .child(codicon(glyph, theme::ICON_SIZE_SMALL, tint))
        .aria_label(text.clone())
        .child(div().min_w_0().child(text))
        .test_support()
        .into_any_element()
}

fn label_chip(name: &str, mono: &SharedString) -> impl IntoElement {
    chip()
        .h(theme::room(theme::REBASE_LABEL_CHIP, theme::TEXT_XS))
        .font_family(mono.clone())
        .text_size(theme::code(theme::TEXT_XS))
        .border_color(color(theme::PRIMARY))
        .text_color(color(theme::PRIMARY))
        .child(name.to_owned())
}

/// The lane line through a row, and its dot.
fn lane(full: bool) -> impl IntoElement {
    let line = div()
        .absolute()
        .left(size(theme::REBASE_LANE_X))
        .top_0()
        .w(size(theme::GRAPH_LINE_WIDTH))
        .bg(color(theme::BORDER_STRONG));
    if full {
        line.bottom_0()
    } else {
        line.h(size(theme::REBASE_ROW_HEIGHT / 2.))
    }
}

fn button(
    name: &str,
    label: &str,
    primary: bool,
    enabled: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let base = div()
        .id(id(name))
        .h(size(theme::CONTROL_HEIGHT))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .rounded(size(theme::RADIUS_BUTTON))
        .child(label.to_owned());
    let base = if primary {
        base.bg(color(theme::fill(theme::SUCCESS)))
            .text_color(color(theme::ON_FILL))
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(theme::text(theme::TEXT_TAB))
    } else {
        base.border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .font_weight(FontWeight::MEDIUM)
            .text_size(theme::text(theme::TEXT_SM))
    };
    if enabled {
        base.cursor_pointer()
    } else {
        base.opacity(theme::DISABLED_OPACITY)
    }
}

impl RebaseScreen {
    fn header(&self, mono: &SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let editable = self.editable(cx);
        let head = self.plan.as_ref().map(|p| {
            p.head_name
                .clone()
                .unwrap_or_else(|| p.head.0.chars().take(7).collect())
        });
        let head = head.or_else(|| match &self.stage {
            Stage::Stopped(p) => Some(
                p.head_name
                    .clone()
                    .unwrap_or_else(|| p.orig_head.0.chars().take(7).collect()),
            ),
            Stage::Preparing => None,
        });
        let onto = self
            .plan
            .as_ref()
            .map(|p| p.onto.short_id.clone())
            .or_else(|| match &self.stage {
                Stage::Stopped(p) => Some(p.onto.0.chars().take(7).collect()),
                Stage::Preparing => None,
            });
        let mut where_ = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_5))
            .child(codicon(
                Codicon::GitBranch,
                theme::ICON_SIZE_SMALL,
                theme::MUTED,
            ))
            .child(
                div()
                    .id("rebase-head")
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(head.unwrap_or_default())
                    .test_support(),
            )
            .child(div().text_color(color(theme::MUTED)).child("onto"))
            .child(codicon(
                Codicon::GitCommit,
                theme::ICON_SIZE_SMALL,
                theme::MUTED,
            ))
            .child(
                div()
                    .id("rebase-onto")
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(onto.unwrap_or_default())
                    .test_support(),
            );
        // The header names the base by its first label; the base row has all.
        if let Some(label) = self.plan.as_ref().and_then(|p| p.onto_labels.first()) {
            where_ = where_.child(label_chip(label, mono));
        }
        let count = self.plan.as_ref().map(|p| {
            let n = p.commits.len();
            format!("{n} commit{}", if n == 1 { "" } else { "s" })
        });
        let after = self.todo.as_ref().map(|t| {
            let n = t.commits_after();
            format!(
                "{n} commit{} after the rebase",
                if n == 1 { "" } else { "s" }
            )
        });
        div()
            .id("rebase-header")
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_14))
            .pt(size(theme::REBASE_HEADER_TOP))
            .pb(size(theme::REBASE_HEADER_BOTTOM))
            .px(size(theme::REBASE_HEADER_X))
            .whitespace_nowrap()
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(theme::text(theme::TEXT_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("Interactive Rebase"),
            )
            .child(where_)
            .children(count.map(|c| {
                div()
                    .flex_shrink_0()
                    .text_color(color(theme::MUTED))
                    .child(c)
            }))
            .child(div().flex_1())
            .children(after.map(|a| {
                div()
                    .id("rebase-after")
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(a.clone())
                    .child(a)
                    .test_support()
            }))
            .when(self.todo.is_some(), |this| {
                this.child(
                    chip()
                        .id("rebase-reset")
                        .h(theme::room(theme::REBASE_HEADER_CHIP, theme::TEXT_BASE))
                        .when(editable, |c| c.cursor_pointer())
                        .when(!editable, |c| c.opacity(theme::DISABLED_OPACITY))
                        .child("Reset")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reset(cx)))
                        .test_support(),
                )
                .child(
                    chip()
                        .h(theme::room(theme::REBASE_HEADER_CHIP, theme::TEXT_BASE))
                        .child("Newest first")
                        .child(div().text_color(color(theme::MUTED)).child("\u{25be}")),
                )
            })
            .test_support()
    }

    fn stop_line(&self, cx: &App) -> Option<AnyElement> {
        let Stage::Stopped(progress) = &self.stage else {
            return None;
        };
        let (head, reason) = stop_text(progress, self.conflicts(cx));
        Some(
            div()
                .id("rebase-stopped")
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .px(size(theme::REBASE_HEADER_X))
                .pb(size(theme::REBASE_HEADER_BOTTOM))
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .font_weight(FontWeight::MEDIUM)
                        .child(head),
                )
                .child(
                    div()
                        .id("rebase-reason")
                        .aria_label(reason.clone())
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(match progress.reason {
                            StopReason::Conflict | StopReason::Message(_) => theme::WARNING,
                            _ => theme::MUTED,
                        }))
                        .child(reason)
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        )
    }

    fn row(
        &self,
        i: usize,
        commit: &PlannedCommit,
        action: RebaseAction,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let editable = self.editable(cx);
        let tint = action_color(action);
        let selected = i == self.selected && self.stage == Stage::Preparing;
        let summary_color = match action {
            RebaseAction::Drop => theme::SUBTLE,
            RebaseAction::Squash | RebaseAction::Fixup => theme::MUTED,
            _ => theme::FOREGROUND_BRIGHT,
        };
        let dot = div()
            .relative()
            .flex_shrink_0()
            .size(size(theme::REBASE_DOT))
            .rounded_full()
            .border(size(theme::REBASE_DOT_BORDER))
            .border_color(color(tint))
            .when(action != RebaseAction::Drop, |d| {
                d.bg(color(theme::BACKGROUND))
            });
        let chip = div()
            .id(id(format!("rebase-action-{i}")))
            .w(size(theme::REBASE_ACTION_WIDTH))
            .h(size(theme::REBASE_ACTION_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .pl(size(theme::SPACE_10))
            .pr(size(theme::SPACE_8))
            .rounded(size(theme::RADIUS_CHIP))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .font_family(mono.clone())
            .text_size(theme::code(theme::TEXT_BASE))
            .text_color(color(tint))
            .aria_label(action.label())
            .child(action.label())
            .child(codicon(
                Codicon::ChevronDown,
                theme::ICON_SIZE_SMALL - 3.,
                tint,
            ))
            .when(editable, |c| c.cursor_pointer())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.cycle(i, cx);
                this.focus(window, cx);
            }))
            .test_support();
        let label: SharedString = commit.summary.clone().into();
        let grip = div()
            .id(id(format!("rebase-grip-{i}")))
            .px(size(theme::SPACE_2))
            .text_color(color(theme::MUTED))
            .child("\u{22ee}\u{22ee}")
            .when(editable, |g| {
                g.cursor_grab().on_drag(
                    DraggedRebaseRow {
                        index: i,
                        label: label.clone(),
                    },
                    |drag, _, _, cx| cx.new(|_| drag.clone()),
                )
            })
            .test_support();
        div()
            .id(id(format!("rebase-row-{i}")))
            .relative()
            .h(size(theme::REBASE_ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .pl(size(theme::SPACE_10))
            .pr(size(theme::SPACE_12))
            .border_b_1()
            .border_color(color(theme::PANEL))
            .whitespace_nowrap()
            .cursor_pointer()
            .when(selected, |r| r.bg(color(theme::SELECTED)))
            .child(lane(true))
            .child(dot)
            .child(chip)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(color(summary_color))
                    .when(action == RebaseAction::Drop, |d| d.line_through())
                    .child(commit.summary.clone()),
            )
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(tint))
                    .child(action.note()),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(age(commit.time)),
            )
            .child(
                div()
                    .w(size(theme::REBASE_ID_WIDTH))
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_BASE))
                    .text_color(color(theme::MUTED))
                    .child(commit.short_id.clone()),
            )
            .child(grip)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select(i, cx);
                this.focus(window, cx);
            }))
            .drag_over::<DraggedRebaseRow>(move |style, drag, _, _| {
                let line = color(theme::PRIMARY);
                if drag.index > i {
                    style.border_b_2().border_color(line)
                } else if drag.index < i {
                    style.border_t_2().border_color(line)
                } else {
                    style
                }
            })
            .on_drop(
                cx.listener(move |this, drag: &DraggedRebaseRow, window, cx| {
                    this.move_row(drag.index, i, cx);
                    this.focus(window, cx);
                }),
            )
            .test_support()
            .into_any_element()
    }

    fn message_field(&self, commit: usize) -> Option<AnyElement> {
        let field = self.message_inputs.get(&commit)?;
        Some(
            div()
                .id(id(format!("rebase-message-{commit}")))
                .flex_shrink_0()
                .flex()
                .gap(size(theme::SPACE_12))
                .py(size(theme::SPACE_8))
                .pl(size(theme::REBASE_MESSAGE_INSET))
                .pr(size(theme::SPACE_12))
                .border_b_1()
                .border_color(color(theme::PANEL))
                .child(
                    div()
                        .pt(size(theme::SPACE_4))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Message"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(size(theme::SPACE_8))
                        .py(size(theme::SPACE_4))
                        .rounded(size(theme::RADIUS_CHIP))
                        .border_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .bg(color(theme::SUNKEN))
                        .child(
                            Textarea::new(&field.input)
                                .appearance(false)
                                .text_size(theme::text(theme::TEXT_TAB)),
                        ),
                )
                .test_support()
                .into_any_element(),
        )
    }

    fn base_row(&self, plan: &RebasePlan, mono: &SharedString) -> AnyElement {
        let mut row = div()
            .id("rebase-base")
            .relative()
            .h(size(theme::REBASE_ROW_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .pl(size(theme::SPACE_10))
            .pr(size(theme::SPACE_12))
            .bg(color(theme::ELEVATED))
            .rounded_b(size(theme::RADIUS_BUTTON))
            .whitespace_nowrap()
            .child(lane(false))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .size(size(theme::REBASE_DOT))
                    .rounded_full()
                    .bg(color(theme::SUBTLE)),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_color(color(theme::MUTED))
                    .child(plan.onto.summary.clone()),
            );
        for label in &plan.onto_labels {
            row = row.child(label_chip(label, mono));
        }
        row.child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("base, not changed"),
        )
        .child(div().flex_1())
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(age(plan.onto.time)),
        )
        .child(
            div()
                .w(size(theme::REBASE_ID_WIDTH))
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_BASE))
                .text_color(color(theme::MUTED))
                .child(plan.onto.short_id.clone()),
        )
        .child(div().w(size(theme::SPACE_10)))
        .test_support()
        .into_any_element()
    }

    fn list(&self, mono: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div()
            .id("rebase-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(size(theme::SPACE_12))
            .pb(size(theme::SPACE_14))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(color(theme::BORDER));
        if let (Some(plan), Some(todo)) = (&self.plan, &self.todo) {
            // Newest first, as the Git Graph draws them, down to the base;
            // a group's message is under its head, the group's last row.
            let groups = todo.groups();
            for (i, entry) in todo.entries().iter().enumerate().rev() {
                let commit = &plan.commits[entry.commit];
                list = list.child(self.row(i, commit, entry.action, mono, cx));
                if groups.iter().any(|g| g.head == i)
                    && let Some(field) = self.message_field(entry.commit)
                {
                    list = list.child(field);
                }
            }
            list = list.child(self.base_row(plan, mono));
            if let Some(text) = published_text(plan) {
                list = list.child(notice(
                    "rebase-published",
                    Codicon::Info,
                    theme::PRIMARY,
                    text,
                ));
            }
            if plan.merges_skipped > 0 {
                let n = plan.merges_skipped;
                list = list.child(notice(
                    "rebase-merges",
                    Codicon::Info,
                    theme::PRIMARY,
                    format!(
                        "{n} merge commit{} {} flattened: {} commits are replayed in line.",
                        if n == 1 { "" } else { "s" },
                        if n == 1 { "is" } else { "are" },
                        if n == 1 { "its" } else { "their" }
                    ),
                ));
            }
            if self.stage == Stage::Preparing
                && let Some(text) = self.blocker(cx)
            {
                let name = if plan.commits.is_empty() {
                    "rebase-empty"
                } else {
                    "rebase-problem"
                };
                list = list.child(notice(name, Codicon::Warning, theme::WARNING, text));
            }
        }
        if let Some(error) = &self.error {
            list = list.child(notice(
                "rebase-error",
                Codicon::Warning,
                theme::DANGER,
                error.clone(),
            ));
        }
        list.into_any_element()
    }

    fn footer(&self, mono: &SharedString, cx: &mut Context<Self>) -> impl IntoElement {
        let key = |letter: &str, rest: &str| {
            div()
                .flex()
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .underline()
                        .child(letter.to_owned()),
                )
                .child(rest.to_owned())
        };
        let running = self.running(cx);
        let primary = match self.stage {
            Stage::Preparing => {
                let enabled = self.can_start(cx);
                button("rebase-start", "Start Rebase", true, enabled)
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_XS))
                            .font_weight(FontWeight::NORMAL)
                            .opacity(0.75)
                            .child(crate::git_panel::COMMIT_HINT),
                    )
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.start(window, cx)),
                    )
                    .test_support()
            }
            Stage::Stopped(_) => {
                let enabled = self.can_continue(cx);
                button("rebase-continue", "Continue", true, enabled)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.continue_rebase(window, cx)
                    }))
                    .test_support()
            }
        };
        div()
            .id("rebase-footer")
            .h(size(theme::REBASE_FOOTER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_14))
            .px(size(theme::SPACE_16))
            .border_t_1()
            .border_color(color(theme::BORDER))
            .bg(color(theme::PANEL))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .whitespace_nowrap()
            .child(key("p", "ick"))
            .child(key("r", "eword"))
            .child(key("e", "dit"))
            .child(key("s", "quash"))
            .child(key("f", "ixup"))
            .child(key("d", "rop"))
            .child(
                div()
                    .flex()
                    .gap(size(theme::SPACE_4))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child("alt \u{2191}\u{2193}"),
                    )
                    .child("move"),
            )
            .child(div().flex_1())
            .when(running, |f| f.child("Rebasing\u{2026}"))
            .child(primary)
            .child(
                button("rebase-abort", "Abort", false, !running)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.abort(window, cx)),
                    )
                    .test_support(),
            )
            .test_support()
    }
}

impl Render for RebaseScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_messages(window, cx);
        let mono = Fonts::mono(cx);
        div()
            .id("rebase")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(color(theme::BACKGROUND))
            .text_size(theme::text(theme::TEXT_BASE))
            .child(self.header(&mono, cx))
            .children(self.stop_line(cx))
            .child(self.list(&mono, cx))
            .child(self.footer(&mono, cx))
            .test_support()
    }
}

// ── The window's side ───────────────────────────────────────────────

impl Shell {
    /// "Rebase current branch on this Commit…": reads the plan onto `onto`
    /// and opens the tab; on a rebase in progress, opens it stopped.
    pub(crate) fn open_rebase(
        &mut self,
        repo: RepoId,
        onto: CommitId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (source, in_progress) = {
            let git = self.git.read(cx);
            let Some(block) = git.repos.get(repo) else {
                return;
            };
            (
                block.repo.clone(),
                block.status.as_ref().is_some_and(|s| s.rebase.is_some()),
            )
        };
        if in_progress {
            self.set_rebase_screen(repo, None, window, cx);
            return;
        }
        let task = cx
            .background_executor()
            .spawn(async move { source.rebase_plan(&onto) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(plan) => this.set_rebase_screen(repo, Some(plan), window, cx),
                Err(error) => crate::toast::show(
                    crate::toast::Toast::error(format!("Could not read the rebase: {error}")),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    fn set_rebase_screen(
        &mut self,
        repo: RepoId,
        plan: Option<RebasePlan>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let git = self.git.clone();
        let screen = cx.new(|cx| RebaseScreen::new(repo, plan, git, cx));
        let subscription = cx.subscribe_in(
            &screen,
            window,
            |this, screen, event: &RebaseScreenEvent, window, cx| {
                let repo = screen.read(cx).repo;
                this.close_rebase(cx);
                if *event == RebaseScreenEvent::Done {
                    this.open_graph(repo, cx);
                    this.graph_select(None, cx);
                    this.graph_status_changed(repo, cx);
                    let _ = window;
                }
            },
        );
        self.rebase = Some((screen.clone(), subscription));
        self.select_center(CenterTab::Rebase, cx);
        let focus = screen.read(cx).focus.clone();
        window.focus(&focus, cx);
    }

    /// Drops the tab, back to the tab before it.
    pub(crate) fn close_rebase(&mut self, cx: &mut Context<Self>) {
        self.rebase = None;
        if self.center == CenterTab::Rebase {
            let back = match self.previous {
                CenterTab::Rebase => CenterTab::Graph,
                other => self.live_tab(other, cx),
            };
            self.center = back;
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// The close button of the tab: like Abort before Start; a stopped
    /// rebase stays in progress and the status bar opens it again.
    pub(crate) fn close_rebase_tab(&mut self, cx: &mut Context<Self>) {
        if let Some((screen, _)) = &self.rebase
            && screen.read(cx).running(cx)
        {
            return;
        }
        self.close_rebase(cx);
    }

    /// The repository the status bar speaks of: the tab's, else the graph's.
    fn rebase_repo(&self, cx: &App) -> Option<RepoId> {
        match &self.rebase {
            Some((screen, _)) => Some(screen.read(cx).repo),
            None => self.graph.read(cx).repo,
        }
    }

    /// The status bar's rebase text, while the tab exists or the shown
    /// repository has a rebase in progress.
    pub(crate) fn rebase_status(&self, cx: &App) -> Option<String> {
        if let Some((screen, _)) = &self.rebase {
            let screen = screen.read(cx);
            if screen.running(cx) {
                return Some("Rebasing\u{2026}".into());
            }
            if screen.stage == Stage::Preparing {
                return Some("Rebase in preparation \u{b7} nothing changed yet".into());
            }
        }
        let repo = self.rebase_repo(cx)?;
        let progress = self
            .git
            .read(cx)
            .repos
            .get(repo)?
            .status
            .as_ref()?
            .rebase
            .clone()?;
        let at = progress
            .stopped_at
            .map(|c| format!(" at {}", c.short_id))
            .unwrap_or_default();
        Some(format!(
            "Rebase stopped{at} \u{b7} {}/{}",
            progress.step, progress.total
        ))
    }

    /// The status bar's rebase text was clicked.
    pub(crate) fn show_rebase(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((screen, _)) = &self.rebase {
            let screen = screen.clone();
            self.select_center(CenterTab::Rebase, cx);
            let focus = screen.read(cx).focus.clone();
            window.focus(&focus, cx);
            return;
        }
        if let Some(repo) = self.rebase_repo(cx) {
            self.set_rebase_screen(repo, None, window, cx);
        }
    }

    /// A status read finished: a stopped tab whose rebase went away (ended
    /// in a terminal) closes.
    pub(crate) fn rebase_status_changed(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        let Some((screen, _)) = &self.rebase else {
            return;
        };
        let screen = screen.clone();
        if screen.read(cx).repo != repo || screen.read(cx).running(cx) {
            return;
        }
        let progress = screen.read(cx).status_progress(cx);
        screen.update(cx, |screen, cx| match (&screen.stage, progress) {
            (Stage::Stopped(_), None) => cx.emit(RebaseScreenEvent::Close),
            (Stage::Stopped(old), Some(new)) if old.step != new.step => {
                screen.stage = Stage::Stopped(new);
                cx.notify();
            }
            _ => {}
        });
    }

    /// The tab's body.
    pub(crate) fn rebase_body(&self) -> Option<AnyElement> {
        self.rebase
            .as_ref()
            .map(|(screen, _)| screen.clone().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use coris_git::{CommitId, StoppedCommit};
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    fn planned(n: usize, published: bool) -> PlannedCommit {
        PlannedCommit {
            id: CommitId(format!("{n:0>40}")),
            short_id: format!("{n:0>7}"),
            summary: format!("c{n}"),
            message: format!("c{n}"),
            time: 0,
            published,
        }
    }

    fn plan() -> RebasePlan {
        RebasePlan {
            head: CommitId("h".into()),
            head_name: Some("agent/refund".into()),
            onto: planned(9, false),
            onto_labels: vec!["main".into()],
            commits: vec![planned(0, true), planned(1, true), planned(2, false)],
            merges_skipped: 0,
            upstream: Some("origin/agent/refund".into()),
            ahead: 1,
            published_on: vec!["origin/agent/refund".into()],
        }
    }

    #[test]
    fn the_published_notice_names_the_branch_or_the_remote_branches() {
        let mut p = plan();
        assert_eq!(
            published_text(&p).unwrap(),
            "agent/refund is pushed (\u{2191}1 not yet). After this rebase it needs a force push \
             with lease."
        );
        p.ahead = 0;
        assert_eq!(
            published_text(&p).unwrap(),
            "agent/refund is pushed. After this rebase it needs a force push with lease."
        );
        p.upstream = None;
        p.published_on = vec!["origin/other".into()];
        assert_eq!(
            published_text(&p).unwrap(),
            "2 of these commits are on origin/other. Rewriting them means a force push with \
             lease there."
        );
        p.published_on.clear();
        assert_eq!(published_text(&p), None);
    }

    #[test]
    fn the_stop_line_says_where_and_why() {
        let progress = RebaseProgress {
            onto: CommitId("o".into()),
            head_name: Some("topic".into()),
            orig_head: CommitId("h".into()),
            step: 1,
            total: 3,
            stopped_at: Some(StoppedCommit {
                id: CommitId("d2a91b4".into()),
                short_id: "d2a91b4".into(),
                summary: "Cover partial refunds".into(),
            }),
            reason: StopReason::Conflict,
        };
        let (head, reason) = stop_text(&progress, 1);
        assert_eq!(head, "Stopped at d2a91b4 Cover partial refunds \u{b7} 1/3");
        assert!(reason.starts_with("Conflicts in 1 file."));
        let edit = RebaseProgress {
            reason: StopReason::Edit,
            ..progress.clone()
        };
        assert!(stop_text(&edit, 0).1.starts_with("Stopped to amend."));
        let message = RebaseProgress {
            reason: StopReason::Message("frozen".into()),
            ..progress
        };
        assert!(stop_text(&message, 0).1.contains("frozen"));
    }

    // ── Window tests ────────────────────────────────────────────────

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// `main` at "base"; `topic` (checked out) with three commits. Any editor
    /// git opened would fail (FR-004).
    fn topic(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        for (key, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.editor", "false"),
            ("sequence.editor", "false"),
        ] {
            git(proj, &["config", key, value]);
        }
        write(proj, "a.txt", "a\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "base"]);
        git(proj, &["switch", "-q", "-c", "topic"]);
        for (file, message) in [
            ("one.rs", "Add one"),
            ("two.rs", "Add two"),
            ("three.rs", "Add three"),
        ] {
            write(proj, file, file);
            git(proj, &["add", "."]);
            git(proj, &["commit", "-q", "-m", message]);
        }
    }

    /// `topic`, with its first two commits pushed to `origin/topic`.
    fn pushed(proj: &Path) {
        topic(proj);
        let origin = proj.parent().unwrap().join("origin.git");
        git(
            proj.parent().unwrap(),
            &["init", "-q", "--bare", "origin.git"],
        );
        git(proj, &["remote", "add", "origin", origin.to_str().unwrap()]);
        git(proj, &["push", "-q", "origin", "HEAD~1:refs/heads/topic"]);
        git(proj, &["fetch", "-q", "origin"]);
        git(proj, &["branch", "-q", "--set-upstream-to", "origin/topic"]);
    }

    /// `main` gets its own `one.rs`, so "Add one" conflicts onto it.
    fn conflicting(proj: &Path) {
        topic(proj);
        git(proj, &["switch", "-q", "main"]);
        write(proj, "one.rs", "main's one");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "One on main"]);
        git(proj, &["switch", "-q", "topic"]);
    }

    fn open(cx: &mut TestAppContext, setup: impl FnOnce(&Path)) -> Opened {
        let o = open_proj(cx, setup);
        click(cx, o.window, "center-tab-Graph");
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
        o
    }

    fn menu(cx: &mut TestAppContext, o: &Opened, summary: &str, item: &str) {
        let at = cx.update(|cx| {
            o.shell
                .read(cx)
                .graph
                .read(cx)
                .rows
                .iter()
                .position(|r| r.commit.summary == summary)
                .unwrap_or_else(|| panic!("no row {summary:?}"))
        });
        let id = format!("graph-row-{at}");
        with(cx, o.window, |window, cx| window.right_click(id, cx));
        cx.run_until_parked();
        click(cx, o.window, item);
    }

    fn open_rebase(cx: &mut TestAppContext, setup: impl FnOnce(&Path), onto: &str) -> Opened {
        let o = open(cx, setup);
        menu(cx, &o, onto, "graph-menu-rebase");
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
        o
    }

    fn screen(cx: &mut TestAppContext, o: &Opened) -> Option<Entity<RebaseScreen>> {
        cx.update(|cx| o.shell.read(cx).rebase.as_ref().map(|(s, _)| s.clone()))
    }

    fn read<R>(cx: &mut TestAppContext, o: &Opened, f: impl FnOnce(&RebaseScreen, &App) -> R) -> R {
        let screen = screen(cx, o).expect("the tab is open");
        cx.update(|cx| f(screen.read(cx), cx))
    }

    fn summaries(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        read(cx, o, |s, _| {
            let plan = s.plan.as_ref().unwrap();
            s.todo
                .as_ref()
                .unwrap()
                .entries()
                .iter()
                .map(|e| plan.commits[e.commit].summary.clone())
                .collect()
        })
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &str) {
        let key = key.to_owned();
        with(cx, o.window, move |window, cx| window.press(&key, cx));
        cx.run_until_parked();
    }

    fn trust(cx: &mut TestAppContext, o: &Opened) {
        assert!(present(cx, o.window, "dialog"), "the first write asks");
        click(cx, o.window, "dialog-confirm");
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
    }

    fn subjects(o: &Opened) -> Vec<String> {
        git(
            &o.proj(),
            &["log", "--reverse", "--format=%s", "main..HEAD"],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }

    #[gpui_kit::test]
    fn the_menu_opens_the_tab_newest_first_with_the_base_last(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        assert!(present(cx, o.window, "rebase"));
        assert!(present(cx, o.window, "center-tab-Rebase"));
        assert_eq!(summaries(cx, &o), ["Add one", "Add two", "Add three"]);
        for i in 0..3 {
            assert_eq!(label(cx, o.window, &format!("rebase-action-{i}")), "pick");
        }
        assert!(present(cx, o.window, "rebase-base"));
        // Drawn as the Git Graph: the newest on top, the base under the oldest.
        let tops = with(cx, o.window, |window, _| {
            [
                "rebase-row-2",
                "rebase-row-1",
                "rebase-row-0",
                "rebase-base",
            ]
            .map(|id| window.find(id).bounds().top())
        });
        assert!(tops.is_sorted(), "{tops:?}");
        assert_eq!(read(cx, &o, |s, _| s.selected), 2, "the top row");
        assert!(!present(cx, o.window, "rebase-published"), "nothing pushed");
        assert_eq!(
            label(cx, o.window, "status-rebase"),
            "Rebase in preparation \u{b7} nothing changed yet"
        );

        // Closing before Start changes nothing; HEAD's own row has no entry.
        click(cx, o.window, "center-tab-Rebase-close");
        assert!(!present(cx, o.window, "rebase"));
        menu(cx, &o, "Add three", "graph-menu-rebase");
        assert!(screen(cx, &o).is_none(), "disabled on HEAD");
    }

    /// ⌘W closes the tab before Start, as its close mark does.
    #[gpui_kit::test]
    fn close_tab_closes_the_rebase_tab(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        cx.simulate_keystrokes(o.window.into(), crate::editing::CLOSE_KEY);
        cx.run_until_parked();
        assert!(!present(cx, o.window, "rebase"));
        assert!(!present(cx, o.window, "center-tab-Rebase"));
    }

    #[gpui_kit::test]
    fn actions_cycle_and_keys_set_and_move_them(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        for _ in 0..3 {
            click(cx, o.window, "rebase-action-0");
        }
        assert_eq!(
            label(cx, o.window, "rebase-action-0"),
            "drop",
            "skips squash and fixup"
        );
        press(cx, &o, "p");
        assert_eq!(label(cx, o.window, "rebase-action-0"), "pick");
        press(cx, &o, "s");
        assert!(present(cx, o.window, "rebase-problem"));
        assert!(!read(cx, &o, |s, cx| s.can_start(cx)));
        press(cx, &o, "p");
        assert!(!present(cx, o.window, "rebase-problem"));
        assert!(read(cx, &o, |s, cx| s.can_start(cx)));

        // Up on the screen is later in the todo.
        click(cx, o.window, "rebase-row-0");
        press(cx, &o, "alt-up");
        assert_eq!(summaries(cx, &o), ["Add two", "Add one", "Add three"]);
        assert_eq!(read(cx, &o, |s, _| s.selected), 1);
        press(cx, &o, "up");
        press(cx, &o, "d");
        assert_eq!(label(cx, o.window, "rebase-action-2"), "drop");
        assert_eq!(
            label(cx, o.window, "rebase-after"),
            "2 commits after the rebase"
        );
        click(cx, o.window, "rebase-reset");
        assert_eq!(summaries(cx, &o), ["Add one", "Add two", "Add three"]);
    }

    #[gpui_kit::test]
    fn dragging_a_grip_reorders(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        with(cx, o.window, |window, cx| {
            window.drag_to("rebase-grip-2", "rebase-row-0", cx)
        });
        cx.run_until_parked();
        assert_eq!(summaries(cx, &o), ["Add three", "Add one", "Add two"]);
    }

    #[gpui_kit::test]
    fn reword_and_squash_ask_for_a_message(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        click(cx, o.window, "rebase-row-1");
        press(cx, &o, "r");
        assert!(present(cx, o.window, "rebase-message-1"));
        let screen = screen(cx, &o).unwrap();
        cx.update(|cx| {
            screen.update(cx, |s, cx| {
                s.todo.as_mut().unwrap().set_message(1, " ");
                cx.notify();
            })
        });
        with(cx, o.window, |_, _| ());
        assert!(present(cx, o.window, "rebase-problem"));
        assert!(!read(cx, &o, |s, cx| s.can_start(cx)));

        press(cx, &o, "s");
        assert!(
            present(cx, o.window, "rebase-message-0"),
            "the group's head holds it"
        );
        assert!(!present(cx, o.window, "rebase-message-1"));
    }

    #[gpui_kit::test]
    fn a_pushed_branch_is_flagged_for_a_force_push(cx: &mut TestAppContext) {
        let o = open_rebase(cx, pushed, "base");
        assert!(present(cx, o.window, "rebase-published"));
        assert_eq!(
            label(cx, o.window, "rebase-published"),
            "topic is pushed (\u{2191}1 not yet). After this rebase it needs a force push with \
             lease."
        );
    }

    #[gpui_kit::test]
    fn local_changes_keep_start_disabled(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        write(&o.proj(), "one.rs", "edited");
        let git_panel = cx.update(|cx| o.shell.read(cx).git.clone());
        with(cx, o.window, |window, cx| {
            git_panel.update(cx, |g, cx| g.reload_all_status(window, cx))
        });
        cx.run_until_parked();
        with(cx, o.window, |_, _| ());
        assert!(present(cx, o.window, "rebase-problem"));
        assert!(!read(cx, &o, |s, cx| s.can_start(cx)));
    }

    /// The top row is the newest commit: squash melds it into the row
    /// below, whose message field takes both messages.
    #[gpui_kit::test]
    fn squash_on_the_top_row_melds_it_into_the_row_below(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        press(cx, &o, "s");
        assert_eq!(label(cx, o.window, "rebase-action-2"), "squash");
        assert!(!present(cx, o.window, "rebase-problem"));
        let (row, field) = with(cx, o.window, |window, _| {
            (
                window.find("rebase-row-1").bounds(),
                window.find("rebase-message-1").bounds(),
            )
        });
        assert!(row.bottom() <= field.top(), "the message is under its row");
        click(cx, o.window, "rebase-start");
        trust(cx, &o);
        assert_eq!(subjects(&o), ["Add one", "Add two"]);
    }

    #[gpui_kit::test]
    fn start_of_a_squash_closes_the_tab_with_the_new_history(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        click(cx, o.window, "rebase-row-1");
        press(cx, &o, "s");
        let screen = screen(cx, &o).unwrap();
        cx.update(|cx| {
            screen.update(cx, |s, cx| {
                s.todo.as_mut().unwrap().set_message(0, "One and two");
                cx.notify();
            })
        });
        click(cx, o.window, "rebase-start");
        trust(cx, &o);
        assert!(
            super::tests::screen(cx, &o).is_none(),
            "done closes the tab"
        );
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Graph);
        assert_eq!(subjects(&o), ["One and two", "Add three"]);
    }

    #[gpui_kit::test]
    fn an_edit_stops_and_continue_finishes(cx: &mut TestAppContext) {
        let o = open_rebase(cx, topic, "base");
        click(cx, o.window, "rebase-row-1");
        press(cx, &o, "e");
        click(cx, o.window, "rebase-start");
        trust(cx, &o);
        assert!(present(cx, o.window, "rebase-stopped"));
        assert!(label(cx, o.window, "rebase-reason").starts_with("Stopped to amend."));
        assert!(read(cx, &o, |s, cx| s.can_continue(cx)));
        assert!(label(cx, o.window, "status-rebase").starts_with("Rebase stopped at "));
        click(cx, o.window, "rebase-continue");
        assert!(screen(cx, &o).is_none());
        assert_eq!(subjects(&o), ["Add one", "Add two", "Add three"]);
    }

    #[gpui_kit::test]
    fn a_conflict_waits_for_the_files_and_abort_restores_the_branch(cx: &mut TestAppContext) {
        let o = open_rebase(cx, conflicting, "One on main");
        let before = git(&o.proj(), &["rev-parse", "HEAD"]);
        click(cx, o.window, "rebase-start");
        trust(cx, &o);
        assert!(label(cx, o.window, "rebase-reason").starts_with("Conflicts in 1 file."));
        assert!(!read(cx, &o, |s, cx| s.can_continue(cx)));

        // Closing the tab leaves the rebase in progress; the status bar
        // opens it again, stopped, without rows.
        click(cx, o.window, "center-tab-Rebase-close");
        assert!(screen(cx, &o).is_none());
        click(cx, o.window, "status-rebase");
        assert!(present(cx, o.window, "rebase-stopped"));
        assert!(!present(cx, o.window, "rebase-row-0"));

        click(cx, o.window, "rebase-abort");
        assert!(screen(cx, &o).is_none());
        assert_eq!(git(&o.proj(), &["rev-parse", "HEAD"]), before);
        assert_eq!(git(&o.proj(), &["status", "--porcelain"]), "");
    }
}
