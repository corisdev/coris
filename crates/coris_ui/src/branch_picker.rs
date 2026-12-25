//! The branch picker (`specs/021-source-control-review`): a filter field over
//! the local and remote branches of one repository, with entries that
//! create a branch. It only chooses; the switch or create runs through the
//! git panel, which owns the trust check, the busy state and the error
//! dialog. The same field asks for the optional message of a new stash, as
//! VS Code's quick input does.

use std::time::{SystemTime, UNIX_EPOCH};

use coris_git::{BranchChoice, StashRef, StashScope, is_valid_branch_name};
use gpui_kit::AppContext as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window, div,
};

use crate::git_panel::{BranchOp, BranchOpFinished, RepoId};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{Shell, scrollbars};

/// What the picker is asking for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The list of branches and the create entries.
    Choose,
    /// The name of a branch to create at HEAD.
    NewName,
    /// The name of a branch to create from a ref chosen next.
    NewNameFrom,
    /// The ref to create `name` from.
    PickStart { name: String },
    /// The optional message of a new stash; `title` heads the field.
    StashMessage { scope: StashScope, title: String },
}

/// What the picker reports; the shell acts on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerEvent {
    Close,
    Switch(BranchChoice),
    Create {
        name: String,
        start: Option<BranchStart>,
    },
    /// Push a stash; `None` when the message was left blank.
    Stash {
        scope: StashScope,
        message: Option<String>,
    },
}

/// Where a new branch starts when it is not HEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchStart {
    /// A commit's full id or a ref name.
    Ref(String),
    /// A stash: `git stash branch` (`024-graph-stashes-tags`).
    Stash(StashRef),
}

/// A row the keys move over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Create,
    CreateFrom,
    Branch(usize),
}

pub struct BranchPicker {
    pub repo: RepoId,
    pub(crate) query: Entity<InputState>,
    step: Step,
    choices: Vec<BranchChoice>,
    /// Where a branch made in the `NewName` step starts; `None` is HEAD.
    start: Option<BranchStart>,
    highlighted: usize,
    scroll: ScrollHandle,
    error: Option<String>,
    /// The filter text the highlight and the error were last matched to.
    seen: String,
    _subscription: Subscription,
}

impl EventEmitter<PickerEvent> for BranchPicker {}

impl BranchPicker {
    pub fn new(
        repo: RepoId,
        choices: Vec<BranchChoice>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Select a branch to switch to"));
        let subscription = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.on_change(cx);
            }
        });
        query.update(cx, |query, cx| query.focus(window, cx));
        Self {
            repo,
            query,
            step: Step::Choose,
            choices,
            start: None,
            highlighted: 0,
            scroll: ScrollHandle::new(),
            error: None,
            seen: String::new(),
            _subscription: subscription,
        }
    }

    /// A picker that opens at the name of a new branch starting at `start`
    /// (a commit's full id, or a stash), as the graph's menus ask.
    pub fn new_name_from(
        repo: RepoId,
        choices: Vec<BranchChoice>,
        start: BranchStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut picker = Self::new(repo, choices, window, cx);
        picker.start = Some(start);
        picker.set_step(Step::NewName, "Branch name".into(), window, cx);
        picker
    }

    /// A picker that only asks for the message of a new stash of `scope`.
    pub fn stash_message(
        repo: RepoId,
        scope: StashScope,
        repo_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut picker = Self::new(repo, Vec::new(), window, cx);
        let what = match scope {
            StashScope::All => "Include Untracked",
            StashScope::Staged => "Staged",
        };
        let title = format!("Push Stash \u{2022} {what} \u{2022} {repo_name}");
        picker.set_step(
            Step::StashMessage { scope, title },
            "Stash message".into(),
            window,
            cx,
        );
        picker
    }

    pub fn set_error(&mut self, error: String, cx: &mut Context<Self>) {
        self.error = Some(error);
        cx.notify();
    }

    fn text(&self, cx: &gpui_kit::App) -> String {
        self.query.read(cx).value().to_string()
    }

    /// The rows for the filter: the create entries (only when choosing), then
    /// the branches that contain the text.
    fn items(&self, cx: &gpui_kit::App) -> Vec<Item> {
        let mut items = Vec::new();
        if self.step == Step::Choose {
            items.extend([Item::Create, Item::CreateFrom]);
        }
        if matches!(self.step, Step::Choose | Step::PickStart { .. }) {
            let filter = self.text(cx).trim().to_lowercase();
            items.extend(
                self.choices
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| filter.is_empty() || c.name.to_lowercase().contains(&filter))
                    .map(|(i, _)| Item::Branch(i)),
            );
        }
        items
    }

    /// Follows the field: a new text clears git's last refusal and, while
    /// choosing, aims the highlight at the first branch that matches
    /// instead of at the create entries.
    fn on_change(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text == self.seen {
            return;
        }
        self.seen = text;
        self.error = None;
        if matches!(self.step, Step::Choose | Step::PickStart { .. }) {
            let items = self.items(cx);
            let filtering = !self.seen.trim().is_empty();
            self.highlighted = if filtering {
                items
                    .iter()
                    .position(|i| matches!(i, Item::Branch(_)))
                    .unwrap_or(0)
            } else {
                0
            };
        }
        cx.notify();
    }

    /// The message under the field: why the typed name is no good, else
    /// what git refused.
    fn shown_error(&self, cx: &gpui_kit::App) -> Option<String> {
        if matches!(self.step, Step::NewName | Step::NewNameFrom) {
            let text = self.text(cx);
            let name = text.trim();
            if !name.is_empty()
                && let Some(error) = self.name_error(name)
            {
                return Some(error);
            }
        }
        self.error.clone()
    }

    /// Why `name` cannot be a new branch, if it cannot.
    fn name_error(&self, name: &str) -> Option<String> {
        if let Err(error) = is_valid_branch_name(name) {
            return Some(error.to_string());
        }
        self.choices
            .iter()
            .any(|c| !c.remote && c.name == name)
            .then(|| format!("A branch named {name} already exists"))
    }

    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.items(cx).len();
        if count == 0 {
            return;
        }
        self.highlighted = if down {
            (self.highlighted + 1) % count
        } else {
            (self.highlighted + count - 1) % count
        };
        self.scroll_to_highlight(cx);
        cx.notify();
    }

    /// The list has a heading before its first local and first remote branch.
    fn scroll_to_highlight(&self, cx: &gpui_kit::App) {
        let items = self.items(cx);
        let has = |remote: bool| {
            items
                .iter()
                .take(self.highlighted + 1)
                .any(|item| matches!(item, Item::Branch(i) if self.choices[*i].remote == remote))
        };
        let headings = usize::from(has(false)) + usize::from(has(true));
        self.scroll.scroll_to_item(self.highlighted + headings);
    }

    fn set_step(
        &mut self,
        step: Step,
        placeholder: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step = step;
        self.error = None;
        self.highlighted = 0;
        self.seen = String::new();
        self.query.update(cx, |query, cx| {
            query.set_value("", window, cx);
            query.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    /// Enter: runs the highlighted row, or takes the typed name.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.step.clone() {
            Step::StashMessage { scope, .. } => {
                let message = self.text(cx).trim().to_owned();
                let message = (!message.is_empty()).then_some(message);
                cx.emit(PickerEvent::Stash { scope, message });
            }
            Step::NewName | Step::NewNameFrom => {
                let name = self.text(cx).trim().to_owned();
                if name.is_empty() {
                    return;
                }
                if let Some(error) = self.name_error(&name) {
                    self.set_error(error, cx);
                    return;
                }
                if self.step == Step::NewName {
                    let start = self.start.clone();
                    cx.emit(PickerEvent::Create { name, start });
                } else {
                    let placeholder = format!("Select a ref to create '{name}' from");
                    self.set_step(Step::PickStart { name }, placeholder, window, cx);
                }
            }
            Step::Choose | Step::PickStart { .. } => {
                let items = self.items(cx);
                if let Some(item) = items.get(self.highlighted).copied() {
                    self.run(item, window, cx);
                }
            }
        }
    }

    fn run(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            Item::Create => self.set_step(Step::NewName, "Branch name".into(), window, cx),
            Item::CreateFrom => self.set_step(Step::NewNameFrom, "Branch name".into(), window, cx),
            Item::Branch(i) => {
                let choice = self.choices[i].clone();
                match self.step.clone() {
                    Step::PickStart { name } => cx.emit(PickerEvent::Create {
                        name,
                        start: Some(BranchStart::Ref(choice.name)),
                    }),
                    _ => cx.emit(PickerEvent::Switch(choice)),
                }
            }
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.on_change(cx);
        match event.keystroke.key.as_str() {
            "up" => self.move_highlight(false, cx),
            "down" => self.move_highlight(true, cx),
            "enter" => self.confirm(window, cx),
            "escape" => cx.emit(PickerEvent::Close),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, at: usize, item: Item, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let (id, glyph, label, current, time) = match item {
            Item::Create => (
                "branch-create".to_owned(),
                Codicon::Add,
                "Create new branch\u{2026}".to_owned(),
                false,
                None,
            ),
            Item::CreateFrom => (
                "branch-create-from".to_owned(),
                Codicon::Add,
                "Create new branch from\u{2026}".to_owned(),
                false,
                None,
            ),
            Item::Branch(i) => {
                let c = &self.choices[i];
                (
                    format!("branch-row-{}", c.name),
                    if c.remote {
                        Codicon::Cloud
                    } else {
                        Codicon::GitBranch
                    },
                    c.name.clone(),
                    c.current,
                    c.time,
                )
            }
        };
        div()
            .id(ElementId::Name(id.into()))
            .h(size(theme::MENU_ITEM_HEIGHT))
            .flex_shrink_0()
            .px(size(theme::SPACE_10))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .cursor_pointer()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when(self.highlighted == at, |this| {
                this.bg(color(theme::SELECTED))
            })
            .hover(|style| style.bg(color(theme::SELECTED)))
            .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED))
            .child(div().min_w_0().truncate().child(label))
            .child(div().flex_1())
            .when_some(time, |this, time| {
                this.child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(age(time, now)),
                )
            })
            .when(current, |this| {
                this.child(codicon(
                    Codicon::Check,
                    theme::ICON_SIZE_SMALL,
                    theme::SUCCESS,
                ))
            })
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.run(item, window, cx)),
            )
            .test_support()
            .into_any_element()
    }
}

fn section(text: &'static str) -> impl IntoElement {
    div()
        .h(size(theme::MENU_ITEM_HEIGHT))
        .flex_shrink_0()
        .px(size(theme::SPACE_10))
        .flex()
        .items_center()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text)
}

impl Render for BranchPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.on_change(cx);
        let error = self.shown_error(cx);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let items = self.items(cx);
        let stash_title = match &self.step {
            Step::StashMessage { title, .. } => Some(title.clone()),
            _ => None,
        };
        let mut list = div()
            .id("branch-picker-list")
            .flex()
            .flex_col()
            .max_h(size(theme::PICKER_LIST_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pb(size(theme::MENU_PADDING));
        let mut shown_local = false;
        let mut shown_remote = false;
        for (at, item) in items.iter().copied().enumerate() {
            if let Item::Branch(i) = item {
                if self.choices[i].remote && !shown_remote {
                    shown_remote = true;
                    list = list.child(section("remote branches"));
                } else if !self.choices[i].remote && !shown_local {
                    shown_local = true;
                    list = list.child(section("branches"));
                }
            }
            list = list.child(self.row(at, item, now, cx));
        }
        div()
            .id("branch-picker")
            // Clicks in the picker must not reach the backdrop under it.
            .occlude()
            .w(size(theme::PICKER_WIDTH))
            .flex()
            .flex_col()
            .font_family(Fonts::mono(cx))
            .bg(color(theme::ELEVATED))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .rounded(size(theme::RADIUS_CARD))
            .shadow_lg()
            .overflow_hidden()
            .text_size(theme::code(theme::TEXT_BASE))
            .capture_key_down(
                cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.on_key(event, window, cx)
                }),
            )
            .when_some(stash_title.clone(), |this, title| {
                this.child(
                    div()
                        .id("branch-picker-title")
                        .pt(size(theme::SPACE_8))
                        .px(size(theme::SPACE_10))
                        .flex()
                        .justify_center()
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .aria_label(title.clone())
                        .child(div().min_w_0().truncate().child(title))
                        .test_support(),
                )
            })
            .child(
                div()
                    .p(size(theme::SPACE_8))
                    .child(
                        div()
                            .id("branch-picker-input")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_8))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(if error.is_some() {
                                theme::DANGER
                            } else {
                                theme::PRIMARY
                            }))
                            .bg(color(theme::BACKGROUND))
                            .child(
                                Input::new(&self.query)
                                    .appearance(false)
                                    .px_0()
                                    .text_size(theme::code(theme::TEXT_BASE)),
                            )
                            .test_support(),
                    )
                    .when_some(error, |this, error| {
                        this.child(
                            div()
                                .id("branch-picker-error")
                                .mt(size(theme::SPACE_6))
                                .text_size(theme::code(theme::TEXT_SM))
                                .text_color(color(theme::DANGER))
                                .child(error)
                                .test_support(),
                        )
                    })
                    .when(stash_title.is_some(), |this| {
                        this.child(
                            div()
                                .id("branch-picker-hint")
                                .mt(size(theme::SPACE_6))
                                .px(size(theme::SPACE_2))
                                .text_size(theme::code(theme::TEXT_SM))
                                .text_color(color(theme::FOREGROUND))
                                .child(
                                    "Optional stash message (Press 'Enter' to confirm or \
                                     'Escape' to cancel)",
                                )
                                .test_support(),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .child(list.test_support())
                    .child(scrollbars::top_dropdown(&self.scroll, cx)),
            )
            .test_support()
    }
}

/// "3 days ago": the age of a commit made at `time`, seen at `now` (seconds).
pub fn age(time: i64, now: i64) -> String {
    let seconds = (now - time).max(0);
    let (value, unit) = match seconds {
        0..60 => return "just now".into(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..604_800 => (seconds / 86_400, "day"),
        604_800..2_592_000 => (seconds / 604_800, "week"),
        2_592_000..31_536_000 => (seconds / 2_592_000, "month"),
        _ => (seconds / 31_536_000, "year"),
    };
    format!("{value} {unit}{} ago", if value == 1 { "" } else { "s" })
}

impl Shell {
    /// The branch button of a repository header: loads its branches and
    /// shows the picker.
    pub(crate) fn open_branch_picker(
        &mut self,
        repo: RepoId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_branch_picker_at(repo, None, window, cx);
    }

    /// The same picker; with `start` it opens at the name of a new branch
    /// that starts at that commit.
    pub(crate) fn open_branch_picker_at(
        &mut self,
        repo: RepoId,
        start: Option<BranchStart>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(source) = self.git.read(cx).repos.get(repo).map(|b| b.repo.clone()) else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { source.branch_choices() });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(choices) => this.show_picker(repo, choices, start, window, cx),
                Err(error) => crate::toast::show(
                    crate::toast::Toast::error(format!("Could not list the branches: {error}")),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    /// Stash All Changes or Stash Staged: asks for the optional message.
    pub(crate) fn open_stash_prompt(
        &mut self,
        repo: RepoId,
        scope: StashScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(name) = self.git.read(cx).repos.get(repo).map(|b| b.name.clone()) else {
            return;
        };
        self.close_top_dropdowns(window, cx);
        let picker = cx.new(|cx| BranchPicker::stash_message(repo, scope, &name, window, cx));
        self.watch_picker(picker, window, cx);
    }

    fn show_picker(
        &mut self,
        repo: RepoId,
        choices: Vec<BranchChoice>,
        start: Option<BranchStart>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_top_dropdowns(window, cx);
        let picker = cx.new(|cx| match start {
            Some(start) => BranchPicker::new_name_from(repo, choices, start, window, cx),
            None => BranchPicker::new(repo, choices, window, cx),
        });
        self.watch_picker(picker, window, cx);
    }

    fn watch_picker(
        &mut self,
        picker: Entity<BranchPicker>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            &picker,
            window,
            |this, _, event: &PickerEvent, window, cx| this.on_picker(event.clone(), window, cx),
        )
        .detach();
        self.picker = Some(picker);
        cx.notify();
    }

    fn on_picker(&mut self, event: PickerEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.picker.as_ref().map(|p| p.read(cx).repo) else {
            return;
        };
        let op = match event {
            PickerEvent::Close => {
                self.close_picker(cx);
                return;
            }
            PickerEvent::Stash { scope, message } => {
                self.close_picker(cx);
                self.git.update(cx, |git, cx| {
                    git.run_stash(repo, scope, message, window, cx)
                });
                return;
            }
            PickerEvent::Switch(choice) => {
                self.picker = None;
                BranchOp::Switch(choice)
            }
            // The picker stays until git has answered.
            PickerEvent::Create {
                name,
                start: Some(BranchStart::Stash(stash)),
            } => BranchOp::FromStash { name, stash },
            PickerEvent::Create { name, start } => BranchOp::Create {
                name,
                start: start.map(|start| match start {
                    BranchStart::Ref(start) => start,
                    BranchStart::Stash(_) => unreachable!("matched above"),
                }),
            },
        };
        cx.notify();
        self.git
            .update(cx, |git, cx| git.run_branch(repo, op, window, cx));
    }

    pub(crate) fn close_picker(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        cx.notify();
    }

    /// A switch or create ended: a refused create stays in the picker.
    pub(crate) fn branch_op_finished(&mut self, event: &BranchOpFinished, cx: &mut Context<Self>) {
        let Some(picker) = self.picker.clone() else {
            return;
        };
        if picker.read(cx).repo != event.repo {
            return;
        }
        match &event.create_error {
            Some(error) => picker.update(cx, |picker, cx| picker.set_error(error.clone(), cx)),
            None => self.close_picker(cx),
        }
    }

    /// The overlay: a backdrop that closes on a click, and the picker under
    /// the title bar, centered.
    pub(crate) fn picker_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.picker.clone()?;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("branch-picker-backdrop")
                        .absolute()
                        .inset_0()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_picker(cx))),
                )
                .child(
                    div()
                        .absolute()
                        .top(size(theme::TITLE_BAR_HEIGHT + theme::SPACE_6))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(picker),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::age;
    use crate::theme;

    #[test]
    fn ages_read_as_the_largest_unit() {
        let now = 10_000_000;
        assert_eq!(age(now - 30, now), "just now");
        assert_eq!(age(now - 60, now), "1 minute ago");
        assert_eq!(age(now - 3 * 3_600, now), "3 hours ago");
        assert_eq!(age(now - 2 * 86_400, now), "2 days ago");
        assert_eq!(age(now - 14 * 86_400, now), "2 weeks ago");
        assert_eq!(age(now + 5, now), "just now");
    }

    use std::path::Path;

    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};

    fn git(dir: &Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// `main` and `topic` (which changes `a.txt`), both pushed to a bare
    /// remote next to the project, with `main` checked out.
    fn branches_repo(proj: &Path) {
        git(proj, &["init", "-q", "-b", "main"]);
        write(proj, "a.txt", "base\n");
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "init"]);
        git(proj, &["switch", "-q", "-c", "topic"]);
        write(proj, "a.txt", "topic\n");
        git(proj, &["commit", "-q", "-am", "topic change"]);
        git(proj, &["switch", "-q", "main"]);
        let remote = proj.parent().unwrap().join("remote.git");
        git(
            proj,
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                remote.to_str().unwrap(),
            ],
        );
        git(proj, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(proj, &["push", "-q", "origin", "main", "topic"]);
        git(proj, &["fetch", "-q"]);
    }

    fn open_branches(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, branches_repo);
        click(cx, o.window, "right-tab-Changes");
        o
    }

    fn type_in_picker(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let shell = o.shell.clone();
        let text = text.to_owned();
        with(cx, o.window, move |window, cx| {
            let query = shell
                .read(cx)
                .picker
                .as_ref()
                .unwrap()
                .read(cx)
                .query
                .clone();
            query.update(cx, |query, cx| query.set_value(text, window, cx));
        });
        cx.run_until_parked();
    }

    fn press(cx: &mut TestAppContext, o: &Opened, key: &'static str) {
        with(cx, o.window, |window, cx| window.press(key, cx));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn the_branch_button_lists_the_branches_and_filters_them(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        assert!(!present(cx, o.window, "branch-picker"));
        click(cx, o.window, "branch-proj");
        for id in [
            "branch-picker",
            "branch-picker-input",
            "branch-create",
            "branch-create-from",
            "branch-row-main",
            "branch-row-topic",
            "branch-row-origin/main",
            "branch-row-origin/topic",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert_eq!(
            with(cx, o.window, |w, _| w
                .find("branch-picker")
                .bounds()
                .size
                .width),
            gpui_kit::px(theme::PICKER_WIDTH)
        );

        type_in_picker(cx, &o, "TOP");
        assert!(present(cx, o.window, "branch-row-topic"));
        assert!(present(cx, o.window, "branch-row-origin/topic"));
        assert!(!present(cx, o.window, "branch-row-main"));
        assert!(
            present(cx, o.window, "branch-create"),
            "the create rows stay"
        );

        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "branch-picker"));
    }

    #[gpui_kit::test]
    fn enter_switches_after_the_trust_check(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        click(cx, o.window, "branch-proj");
        type_in_picker(cx, &o, "topic");
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "dialog"), "the first write asks");
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "branch-picker"));
        assert_eq!(label(cx, o.window, "branch-proj"), "topic");
        assert_eq!(git(&o.proj(), &["branch", "--show-current"]), "topic");
    }

    #[gpui_kit::test]
    fn a_remote_branch_is_tracked_on_switch(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            branches_repo(proj);
            git(proj, &["branch", "-q", "-D", "topic"]);
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-row-origin/topic");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(label(cx, o.window, "branch-proj"), "topic");
        assert!(git(&o.proj(), &["branch", "-vv"]).contains("[origin/topic]"));
    }

    #[gpui_kit::test]
    fn create_checks_the_name_and_creates_at_head(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-create");
        assert!(!present(cx, o.window, "branch-row-topic"), "the list hides");

        type_in_picker(cx, &o, "bad..name");
        assert!(present(cx, o.window, "branch-picker-error"));
        press(cx, &o, "enter");
        assert!(present(cx, o.window, "branch-picker"), "nothing runs");

        type_in_picker(cx, &o, "topic");
        assert!(
            present(cx, o.window, "branch-picker-error"),
            "already exists"
        );

        type_in_picker(cx, &o, "fix/x");
        assert!(!present(cx, o.window, "branch-picker-error"));
        press(cx, &o, "enter");
        click(cx, o.window, "dialog-confirm");
        assert!(!present(cx, o.window, "branch-picker"));
        assert_eq!(label(cx, o.window, "branch-proj"), "fix/x");
    }

    #[gpui_kit::test]
    fn create_from_picks_the_start_next(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-create-from");
        type_in_picker(cx, &o, "from-topic");
        press(cx, &o, "enter");
        assert!(
            present(cx, o.window, "branch-row-topic"),
            "the list returns"
        );
        click(cx, o.window, "branch-row-topic");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(label(cx, o.window, "branch-proj"), "from-topic");
        assert_eq!(
            std::fs::read_to_string(o.proj().join("a.txt")).unwrap(),
            "topic\n"
        );
    }

    #[gpui_kit::test]
    fn a_refused_switch_offers_the_four_choices(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        write(&o.proj(), "a.txt", "mine\n");
        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-row-topic");
        click(cx, o.window, "dialog-confirm");
        for id in [
            "dialog-cancel",
            "dialog-stash",
            "dialog-migrate",
            "dialog-force",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert_eq!(
            with(cx, o.window, |w, _| w.find("dialog-cancel").focused()),
            Some(true)
        );
        click(cx, o.window, "dialog-cancel");
        assert_eq!(git(&o.proj(), &["branch", "--show-current"]), "main");

        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-row-topic");
        click(cx, o.window, "dialog-stash");
        assert_eq!(label(cx, o.window, "branch-proj"), "topic");
        assert_eq!(git(&o.proj(), &["stash", "list"]).lines().count(), 1);
    }

    #[gpui_kit::test]
    fn stash_asks_for_an_optional_message(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            branches_repo(proj);
            write(proj, "a.txt", "mine\n");
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "stash-all-proj");
        for id in [
            "branch-picker",
            "branch-picker-title",
            "branch-picker-input",
            "branch-picker-hint",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert!(!present(cx, o.window, "branch-create"), "no list");
        assert!(label(cx, o.window, "branch-picker-title").contains("Include Untracked"));

        // Escape stashes nothing.
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "branch-picker"));
        assert_eq!(git(&o.proj(), &["stash", "list"]), "");

        click(cx, o.window, "stash-all-proj");
        type_in_picker(cx, &o, "  spike on a ");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "branch-picker"));
        click(cx, o.window, "dialog-confirm");
        assert_eq!(
            git(&o.proj(), &["stash", "list", "--format=%gs"]),
            "On main: spike on a"
        );
        assert_eq!(
            std::fs::read_to_string(o.proj().join("a.txt")).unwrap(),
            "base\n"
        );
    }

    #[gpui_kit::test]
    fn a_blank_stash_message_keeps_git_default(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            branches_repo(proj);
            write(proj, "a.txt", "mine\n");
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "stash-all-proj");
        press(cx, &o, "enter");
        click(cx, o.window, "dialog-confirm");
        let list = git(&o.proj(), &["stash", "list", "--format=%gs"]);
        assert!(list.starts_with("WIP on main:"), "{list}");
    }

    #[gpui_kit::test]
    fn force_switch_asks_twice(cx: &mut TestAppContext) {
        let o = open_branches(cx);
        write(&o.proj(), "a.txt", "mine\n");
        click(cx, o.window, "branch-proj");
        click(cx, o.window, "branch-row-topic");
        click(cx, o.window, "dialog-confirm");
        click(cx, o.window, "dialog-force");
        assert!(
            present(cx, o.window, "dialog-confirm"),
            "the destructive level"
        );
        assert_eq!(git(&o.proj(), &["branch", "--show-current"]), "main");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(git(&o.proj(), &["branch", "--show-current"]), "topic");
        assert_eq!(
            std::fs::read_to_string(o.proj().join("a.txt")).unwrap(),
            "topic\n"
        );
    }

    /// `083` US1.11: the lists at the top of the window close each other.
    #[gpui_kit::test]
    fn the_picker_and_the_other_top_lists_close_each_other(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            branches_repo(proj);
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "branch-proj");
        assert!(present(cx, o.window, "branch-picker"));
        crate::lsp::tests::act(cx, &o, |s, w, cx| s.toggle_lsp_panel(w, cx));
        assert!(!present(cx, o.window, "branch-picker"));
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "lsp-panel"));
        let shell = cx.update(|cx| o.shell.read(cx).focus.clone());
        let focused = crate::git_panel::tests::with(cx, o.window, |w, cx| w.focused(cx));
        assert_eq!(focused, Some(shell), "not the closed picker's field");

        for id in ["lsp-panel", "quick-pick"] {
            click(cx, o.window, "branch-proj");
            assert!(present(cx, o.window, "branch-picker"));
            let repo = cx.update(|cx| o.shell.read(cx).picker.as_ref().unwrap().read(cx).repo);
            crate::lsp::tests::act(cx, &o, move |s, w, cx| match id {
                "lsp-panel" => s.toggle_lsp_panel(w, cx),
                _ => s.open_palette_files(w, cx),
            });
            assert!(!present(cx, o.window, "branch-picker"), "{id} closes it");
            crate::lsp::tests::act(cx, &o, move |s, w, cx| s.open_branch_picker(repo, w, cx));
            assert!(present(cx, o.window, "branch-picker"));
            assert!(!present(cx, o.window, id), "it closes {id}");
            press(cx, &o, "escape");
        }
    }

    /// `083` US2: past both headings the highlight stays in view, and the
    /// scrollbar moves the list only.
    #[gpui_kit::test]
    fn a_long_list_follows_the_highlight_and_its_scrollbar(cx: &mut TestAppContext) {
        use crate::scrollbars::tests::{bounds, drag_scrolls};
        let o = open_proj(cx, |proj| {
            branches_repo(proj);
            // All at one commit: the newest come first, then by name.
            for i in 0..20 {
                git(proj, &["branch", &format!("many-{i:02}"), "topic"]);
            }
        });
        click(cx, o.window, "right-tab-Changes");
        click(cx, o.window, "branch-proj");
        for _ in 0..23 {
            press(cx, &o, "down");
        }
        // Two entries, then 22 local branches and the first remote one.
        for _ in 0..2 {
            let list = bounds(cx, o.window, "branch-picker-list");
            let row = bounds(cx, o.window, "branch-row-topic");
            assert!(
                row.top() >= list.top() && row.bottom() <= list.bottom() + gpui_kit::px(1.),
                "{row:?} in {list:?}"
            );
            press(cx, &o, "down");
            press(cx, &o, "down");
            press(cx, &o, "up");
            press(cx, &o, "up");
        }
        for _ in 0..23 {
            press(cx, &o, "up");
        }
        drag_scrolls(cx, o.window, "branch-picker-list", "branch-create");
        assert!(present(cx, o.window, "branch-picker"), "no row was chosen");
    }
}
