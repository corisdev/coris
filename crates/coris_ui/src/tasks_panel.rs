//! The Tasks view of the right sidebar (`specs/033-tasks`, `Tasks.dc.html` @
//! `adafc19`): the running and recent runs, then the folder › source › task
//! tree, and the line that says nothing runs until Run is pressed.
//!
//! What is listed, how a run ends and which rows show are decided in
//! `coris_project::tasks`; this file draws them and forwards the clicks to
//! the shell (`tasking.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_project::tasks::{
    FolderTasks, RecentRow, RunId, RunList, RunState, SourceState, TOOL_LIMIT, TaskDef, TaskKey,
    TaskRow, TaskRun, TaskSource, find_task, folder_key, recent_rows, source_key, tree_rows,
};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement as _, KeyDownEvent, MouseButton, ParentElement as _,
    Pixels, Point, Role, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, TestSupportExt as _, anchored, deferred, div, px,
};

use crate::graph_view::menu_item;
use crate::icons::{Codicon, codicon};
use crate::task_launch::RunningChain;
use crate::tasking::RunIn;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, spinning};
use crate::{Shell, sidebar};

/// The footer of the view (User Story 1, scenario 10).
pub const FOOTER: &str = "Read from the files of each folder. Nothing runs until you press Run.";

const ROW: &str = "task-row";

/// What the Tasks view holds for one window.
pub struct Tasks {
    /// One entry per available workspace folder, in the workspace's order.
    pub(crate) folders: Vec<FolderTasks>,
    pub(crate) runs: RunList,
    /// The runs that wait for others (`076` US3).
    pub(crate) chains: Vec<RunningChain>,
    /// Folder and source rows the user collapsed.
    pub(crate) collapsed: BTreeSet<String>,
    pub(crate) pins: Vec<TaskKey>,
    /// The filter field, while it is shown.
    pub(crate) filter: Option<(Entity<InputState>, Subscription)>,
    /// The task Enter runs.
    pub(crate) selected: Option<TaskKey>,
    pub(crate) focus: FocusHandle,
    /// The task whose More menu is open, and where.
    pub(crate) menu: Option<(TaskKey, Point<Pixels>)>,
    pub(crate) scroll: ScrollHandle,
    /// Repaints the elapsed time of running tasks once a second.
    pub(crate) tick: Option<Task<()>>,
    /// The listing of all folders that is under way.
    pub(crate) listing: Option<Task<()>>,
    /// Folders waiting to be listed again after a change on disk.
    pub(crate) relist: BTreeMap<PathBuf, Task<()>>,
    /// The listed roots that are linked worktrees, each with the workspace
    /// folder it belongs to.
    pub(crate) worktrees: BTreeMap<PathBuf, PathBuf>,
    /// The tools of Refresh that are under way.
    pub(crate) refreshing: Option<Task<()>>,
    /// What went wrong when a source's tool last listed it, by its file.
    pub(crate) tool_states: BTreeMap<PathBuf, SourceState>,
    /// The services Docker reported as up on Refresh, by Compose file.
    pub(crate) compose_up: BTreeMap<PathBuf, usize>,
    /// The environment a tool of Refresh runs with: the login shell's.
    pub(crate) tool_environment: ToolEnvironment,
    /// How long a tool of Refresh may take.
    pub(crate) tool_limit: Duration,
}

pub(crate) type ToolEnvironment = Arc<dyn Fn() -> Vec<(OsString, OsString)> + Send + Sync>;

impl Tasks {
    pub fn new(cx: &mut App) -> Self {
        Self {
            folders: Vec::new(),
            runs: RunList::default(),
            chains: Vec::new(),
            collapsed: BTreeSet::new(),
            pins: Vec::new(),
            filter: None,
            selected: None,
            focus: cx.focus_handle(),
            menu: None,
            scroll: ScrollHandle::new(),
            tick: None,
            listing: None,
            relist: BTreeMap::new(),
            worktrees: BTreeMap::new(),
            refreshing: None,
            tool_states: BTreeMap::new(),
            compose_up: BTreeMap::new(),
            tool_environment: Arc::new(|| coris_terminal::login_environment().to_vec()),
            tool_limit: TOOL_LIMIT,
        }
    }

    /// The text of the filter field; empty when it is hidden.
    pub(crate) fn filter_text(&self, cx: &App) -> String {
        self.filter
            .as_ref()
            .map(|(input, _)| input.read(cx).value().to_string())
            .unwrap_or_default()
    }

    /// The tasks of the tree as drawn now, top to bottom.
    pub(crate) fn visible_tasks(&self, cx: &App) -> Vec<TaskKey> {
        tree_rows(&self.folders, &self.collapsed, &self.filter_text(cx))
            .into_iter()
            .filter_map(|row| match row {
                TaskRow::Task {
                    folder,
                    source,
                    task,
                } => {
                    let folder = &self.folders[folder];
                    let source = &folder.sources[source];
                    Some(TaskKey::of(&folder.root, source, &source.tasks[task]))
                }
                _ => None,
            })
            .collect()
    }
}

/// The name a folder shows: the workspace's name for it, else its last part.
pub(crate) fn folder_name(shell: &Shell, root: &Path) -> String {
    shell
        .workspace
        .projects
        .iter()
        .find(|p| p.root == root)
        .map(|p| p.name.clone())
        .or_else(|| root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// The id part of a task: "api/Cargo.toml/test".
pub(crate) fn task_id(shell: &Shell, key: &TaskKey) -> String {
    format!(
        "{}/{}/{}",
        folder_name(shell, &key.folder),
        key.file.to_string_lossy(),
        key.name
    )
}

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// A 22 px icon button with its label as the accessible name and `tip` as
/// its tooltip. `enabled` false draws it faded and takes no click.
pub(crate) fn icon_button(
    element_id: String,
    label: &'static str,
    tip: impl Into<SharedString>,
    glyph: Codicon,
    glyph_size: f32,
    token: u32,
    enabled: bool,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id(element_id))
        .size(size(theme::ICON_BUTTON_SIZE_SMALL))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHIP))
        .role(Role::Button)
        .aria_label(label)
        .child(codicon(glyph, glyph_size, token))
        .map(|this| {
            if enabled {
                this.cursor_pointer()
                    .hover(|style| style.bg(color(theme::BORDER_STRONG)))
            } else {
                this.opacity(theme::DISABLED_OPACITY)
                    .aria_description(tip.clone())
            }
        })
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// The start of a 22 px row of the view, `inset` from the left.
fn row(inset: f32) -> Div {
    div()
        .relative()
        .w_full()
        .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_5))
        .pl(size(inset))
        .pr(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_BASE))
        .whitespace_nowrap()
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// The command after a task's or a run's name: mono, muted, cut when long.
fn command_text(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .min_w_0()
        .truncate()
        .font_family(cx.global::<Fonts>().mono.clone())
        .text_size(theme::code(theme::TEXT_BRANCH))
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// What a source row says after its label when it has no tasks to show.
fn source_note(tasks: &Tasks, source: &TaskSource) -> Option<(String, Option<String>)> {
    let state = tasks.tool_states.get(&source.file).unwrap_or(&source.state);
    match state {
        SourceState::Listed => {
            let up = tasks.compose_up.get(&source.file)?;
            Some((format!("{up} of {} up", source.tasks.len()), None))
        }
        SourceState::Unreadable { reason } => Some((
            format!(
                "Could not read {}",
                source
                    .file
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
            Some(reason.clone()),
        )),
        SourceState::NeedsRefresh => Some(("Press Refresh to list".into(), None)),
        SourceState::Stale => Some(("May be out of date".into(), None)),
        SourceState::ToolMissing => Some((format!("{} not found", source.kind.tool()), None)),
        SourceState::TimedOut => Some(("Timed out".into(), None)),
    }
}

/// Run in terminal, Run and send failures, More: shown while the row is
/// hovered or selected.
fn task_actions(
    shell: &Shell,
    key: &TaskKey,
    def: &TaskDef,
    base: &str,
    shown: bool,
    cx: &mut Context<Shell>,
) -> Div {
    let folder = folder_name(shell, &key.folder);
    let target = shell.task_target(&key.folder, cx).is_some();
    let off = def.disabled();
    let run_tip = off.unwrap_or("Run in terminal (Enter)").to_string();
    let target = target && off.is_none();
    let send_tip = if let Some(off) = off {
        off.to_string()
    } else if target {
        "Run, and send failures to the session\u{2019}s agent. The output of a failed run is sent without review."
            .to_string()
    } else {
        format!("No session for {folder}")
    };
    let (run_key, send_key, more_key) = (key.clone(), key.clone(), key.clone());
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        // Over the end of the row, so a row that is not hovered keeps its
        // whole width for the command (the design hides them there).
        .absolute()
        .top_0()
        .right(size(theme::SPACE_4))
        .h_full()
        .bg(color(if shown {
            theme::SELECTED
        } else {
            theme::ELEVATED
        }))
        .when(!shown, |this| {
            this.opacity(0.).group_hover(ROW, |style| style.opacity(1.))
        })
        .child(
            icon_button(
                format!("task-run-{base}"),
                "Run in terminal",
                run_tip,
                Codicon::Play,
                13.,
                theme::MUTED,
                off.is_none(),
            )
            .when(off.is_none(), |this| {
                this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.run_task(&run_key, RunIn::NewTerminal, window, cx);
                }))
            })
            .test_support(),
        )
        .child(
            icon_button(
                format!("task-send-{base}"),
                "Run and send failures to the agent",
                send_tip,
                Codicon::Sparkle,
                13.,
                theme::MUTED,
                target,
            )
            .when(target, |this| {
                this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.run_task(&send_key, RunIn::SendFailures, window, cx);
                }))
            })
            .test_support(),
        )
        .child(
            icon_button(
                format!("task-more-{base}"),
                "More",
                "More: Run in\u{2026}, Copy command, Open definition, Pin",
                Codicon::Ellipsis,
                14.,
                theme::MUTED,
                true,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.tasks.menu = Some((more_key.clone(), window.mouse_position()));
                cx.notify();
            }))
            .test_support(),
        )
}

/// A task: in the tree at `inset`, or pinned above it.
fn task_row(
    shell: &Shell,
    key: TaskKey,
    def: &TaskDef,
    inset: f32,
    prefix: &str,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let base = task_id(shell, &key);
    let selected = shell.tasks.selected.as_ref() == Some(&key);
    let actions = task_actions(shell, &key, def, &format!("{prefix}{base}"), selected, cx);
    // Why it cannot run stands where its command would.
    let (text, tip) = match (def.disabled(), def.note()) {
        (Some(why), _) => (why.to_string(), Some(why.to_string())),
        (None, Some(note)) => (
            format!("{} \u{b7} {note}", def.shown),
            Some(note.to_string()),
        ),
        (None, None) => (def.shown.clone(), None),
    };
    let (select_key, label) = (key.clone(), format!("{} {text}", def.name));
    row(inset)
        .id(id(format!("task-{prefix}{base}")))
        .group(ROW)
        .cursor_pointer()
        .role(Role::TreeItem)
        .aria_label(label)
        .aria_selected(selected)
        .when(def.dimmed || def.disabled().is_some(), |this| {
            this.opacity(0.6)
        })
        .map(|this| {
            if selected {
                this.bg(color(theme::SELECTED))
            } else {
                this.hover(|style| style.bg(color(theme::ELEVATED)))
            }
        })
        .child(codicon(Codicon::Tools, 13., theme::MUTED))
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(def.name.clone()),
        )
        .child(command_text(text, cx))
        .when_some(tip, |this, tip| {
            this.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        })
        .child(div().flex_1())
        .child(actions)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.tasks.selected = Some(select_key.clone());
            this.tasks.focus.focus(window, cx);
            cx.notify();
        }))
        .test_support()
        .into_any_element()
}

fn stop_button(run: RunId, cx: &mut Context<Shell>) -> impl gpui_kit::IntoElement {
    icon_button(
        format!("run-stop-{}", run.0),
        "Stop",
        "Stop",
        Codicon::DebugStop,
        11.,
        theme::DANGER,
        true,
    )
    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.stop_run(run, cx);
    }))
    .test_support()
}

/// What a run that ran says beside its state.
fn output_gap(run: &TaskRun) -> Option<SharedString> {
    let note = run.note.clone().filter(|_| run.state != RunState::NotRun)?;
    Some(note.into())
}

/// How many problems the run's output has; a click lists them (`076` US1.6).
fn problem_number(run: &TaskRun, count: usize, cx: &mut Context<Shell>) -> AnyElement {
    let text = if count == 1 {
        "1 problem".to_string()
    } else {
        format!("{count} problems")
    };
    let root = run.root.clone();
    div()
        .id(id(format!("run-problems-{}", run.id.0)))
        .flex_shrink_0()
        .cursor_pointer()
        .role(Role::Button)
        .aria_label(text.clone())
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .hover(|style| style.text_color(color(theme::FOREGROUND_BRIGHT)))
        .child(text)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.show_run_problems(root.clone(), cx);
        }))
        .test_support()
        .into_any_element()
}

/// A run under RUNNING AND RECENT.
fn run_row(shell: &Shell, run: &TaskRun, cx: &mut Context<Shell>) -> AnyElement {
    let run_id = run.id;
    let n = run.id.0;
    let state = match (&run.note, run.state) {
        (Some(note), RunState::NotRun) => note.clone(),
        _ => run.state.text(Instant::now(), run.started),
    };
    let label = match output_gap(run).filter(|_| run.is_test) {
        Some(note) => format!("{} {} {note} {state}", run.name, run.place),
        None => format!("{} {} {state}", run.name, run.place),
    };
    let count = shell.lsp.read(cx).registry.run_count(n);
    let mut problems = (count > 0).then(|| problem_number(run, count, cx));
    let status: AnyElement = match run.state {
        RunState::Running => div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_5))
            .child(spinning(
                codicon(Codicon::Loading, 10., theme::AGENT),
                "task-spinner",
            ))
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(state),
            )
            .child(stop_button(run_id, cx))
            .into_any_element(),
        RunState::Failed { .. } => {
            let target = shell.task_target(&run.task.folder, cx).is_some();
            let tip: SharedString = if target {
                "Send the output to the session\u{2019}s agent".into()
            } else {
                format!("No session for {}", folder_name(shell, &run.task.folder)).into()
            };
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .gap(size(theme::SPACE_5))
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::DANGER))
                        .child(state),
                )
                .children(problems.take())
                .child(
                    div()
                        .id(id(format!("run-send-{n}")))
                        .h(theme::room(20., theme::TEXT_BRANCH))
                        .px(size(theme::SPACE_7))
                        .flex()
                        .items_center()
                        .rounded(size(theme::RADIUS_CHIP))
                        .border_1()
                        .border_color(color(theme::APPROVAL_BORDER))
                        .text_size(theme::text(theme::TEXT_BRANCH))
                        .text_color(color(theme::AGENT))
                        .role(Role::Button)
                        .aria_label("Send to agent")
                        .child("Send to agent")
                        .map(|this| {
                            if target {
                                this.cursor_pointer().on_click(cx.listener(
                                    move |this, _: &ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        this.send_run_to_agent(run_id, window, cx);
                                    },
                                ))
                            } else {
                                this.opacity(theme::DISABLED_OPACITY)
                                    .aria_description(tip.clone())
                            }
                        })
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .test_support(),
                )
                .into_any_element()
        }
        RunState::Passed { .. } => div()
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::SUCCESS))
            .child(state)
            .into_any_element(),
        // Only the task the user started stops the others.
        RunState::Waiting if shell.starts_others(run_id) => div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(size(theme::SPACE_5))
            .child(muted(state))
            .child(stop_button(run_id, cx))
            .into_any_element(),
        RunState::Stopped { .. } | RunState::Waiting | RunState::NotRun => div()
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(state)
            .into_any_element(),
    };
    // A run whose terminal was closed can only run again.
    let again = (run.terminal.is_none() && (run.state.ended() || run.state == RunState::NotRun))
        .then(|| {
            let (key, is_test) = (run.task.clone(), run.is_test);
            icon_button(
                format!("run-again-{n}"),
                "Run again",
                "Run again",
                Codicon::Play,
                13.,
                theme::MUTED,
                true,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                match is_test {
                    true => this.run_tests_of(run_id, window, cx),
                    false => this.run_task(&key, RunIn::NewTerminal, window, cx),
                }
            }))
            .test_support()
        });
    row(theme::SPACE_12)
        .id(id(format!("run-{n}")))
        .cursor_pointer()
        .hover(|style| style.bg(color(theme::ELEVATED)))
        .role(Role::ListItem)
        .aria_label(label)
        .child(codicon(Codicon::Tools, 13., theme::MUTED))
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(run.name.clone()),
        )
        .child(command_text(
            match output_gap(run).filter(|_| run.is_test) {
                // As the design has it: "api · without unsaved changes".
                Some(note) => format!("{} \u{b7} {note}", run.place),
                None => format!("{} \u{b7} {}", run.place, run.command),
            },
            cx,
        ))
        .child(div().flex_1())
        .when_some(output_gap(run).filter(|_| !run.is_test), |this, note| {
            this.child(
                div()
                    .id(id(format!("run-note-{n}")))
                    .aria_label(note.clone())
                    .child(codicon(Codicon::Warning, 13., theme::WARNING))
                    .tooltip(move |window, cx| Tooltip::new(note.clone()).build(window, cx))
                    .test_support(),
            )
        })
        .children(problems)
        .child(status)
        .children(again)
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.show_run(run_id, window, cx);
        }))
        .test_support()
        .into_any_element()
}

fn recent_section(shell: &Shell, cx: &mut Context<Shell>) -> Option<Div> {
    let tasks = &shell.tasks;
    let rows = recent_rows(&tasks.runs, &tasks.pins, &tasks.folders);
    if rows.is_empty() {
        return None;
    }
    let mut section = div().flex().flex_col().flex_shrink_0().child(
        div()
            .id("tasks-recent")
            .h(size(theme::SPACE_24))
            .flex()
            .flex_shrink_0()
            .items_center()
            .pl(size(theme::SPACE_12))
            .text_size(theme::text(theme::TEXT_XS))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(theme::MUTED))
            .child("RUNNING AND RECENT")
            .test_support(),
    );
    for recent in rows {
        let element = match recent {
            RecentRow::Run(run) => tasks.runs.get(run).map(|run| run_row(shell, run, cx)),
            RecentRow::Pinned(key) => find_task(&tasks.folders, &key)
                .map(|(_, def)| task_row(shell, key.clone(), def, theme::SPACE_12, "pinned-", cx)),
        };
        section = section.children(element);
    }
    Some(
        section.child(
            div()
                .h(px(1.))
                .flex_shrink_0()
                .my(size(theme::SPACE_6))
                .bg(color(theme::BORDER)),
        ),
    )
}

fn tree(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    let tasks = &shell.tasks;
    let filter = tasks.filter_text(cx);
    let mut rows = Vec::new();
    for tree_row in tree_rows(&tasks.folders, &tasks.collapsed, &filter) {
        rows.push(match tree_row {
            TaskRow::Folder { folder, expanded } => {
                let listed = &tasks.folders[folder];
                let name = folder_name(shell, &listed.root);
                let key = folder_key(&listed.root);
                let hint = match listed.language {
                    _ if listed.sources.is_empty() => "No tasks found",
                    Some(language) => language,
                    None => "",
                };
                row(theme::SPACE_4)
                    .id(id(format!("tasks-folder-{name}")))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .role(Role::TreeItem)
                    .aria_label(format!("{name} {hint}").trim().to_string())
                    .aria_expanded(expanded)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(sidebar::twisty(Some(expanded)))
                    // A linked worktree, marked as the git panel marks it.
                    .when(tasks.worktrees.contains_key(&listed.root), |this| {
                        this.child(codicon(
                            Codicon::Worktree,
                            theme::ICON_SIZE_SMALL,
                            theme::MUTED,
                        ))
                    })
                    .child(name)
                    .when(!hint.is_empty(), |this| {
                        this.child(muted(hint).font_weight(FontWeight::NORMAL))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_task_row(key.clone(), cx)
                    }))
                    .test_support()
                    .into_any_element()
            }
            TaskRow::Source {
                folder,
                source,
                expanded,
            } => {
                let listed = &tasks.folders[folder];
                let source = &listed.sources[source];
                let name = folder_name(shell, &listed.root);
                let key = source_key(&listed.root, &source.file);
                let note = source_note(tasks, source);
                let tip = note.as_ref().and_then(|(_, tip)| tip.clone());
                let detail = match &note {
                    Some((text, _)) => text.clone(),
                    None => source.detail.clone(),
                };
                row(theme::SPACE_20)
                    .id(id(format!("tasks-source-{name}/{}", source.label)))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .role(Role::TreeItem)
                    .aria_label(format!("{} {detail}", source.label).trim().to_string())
                    .aria_expanded(expanded)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(sidebar::twisty(Some(expanded)))
                    .child(codicon(Codicon::File, 13., theme::MUTED))
                    .child(div().flex_shrink_0().child(source.label.clone()))
                    .child(muted(detail))
                    .when_some(tip, |this, tip| {
                        this.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle_task_row(key.clone(), cx)
                    }))
                    .test_support()
                    .into_any_element()
            }
            TaskRow::Task {
                folder,
                source,
                task,
            } => {
                let listed = &tasks.folders[folder];
                let source = &listed.sources[source];
                let def = &source.tasks[task];
                let key = TaskKey::of(&listed.root, source, def);
                task_row(shell, key, def, 52., "", cx)
            }
        });
    }
    rows
}

/// The More menu of a task, over the window at the pointer.
pub(crate) fn render_menu(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let (key, at) = shell.tasks.menu.clone()?;
    let pinned = shell.tasks.pins.contains(&key);
    // A command of `tasks.json` may hold variables, and its environment is
    // not the terminal's.
    let def = find_task(&shell.tasks.folders, &key).map(|(_, def)| def);
    let can_run = def.is_some_and(|d| d.disabled().is_none());
    let has_command = def.is_some_and(|d| !d.command.is_empty());
    let has_terminal =
        shell.terminals.active_tab().is_some() && def.is_some_and(|d| d.custom.is_none());
    let items: [(&str, &str, MenuItem, bool); 5] = [
        (
            "task-menu-new-terminal",
            "Run in New Terminal",
            MenuItem::NewTerminal,
            can_run,
        ),
        (
            "task-menu-active-terminal",
            "Run in Active Terminal",
            MenuItem::ActiveTerminal,
            has_terminal,
        ),
        (
            "task-menu-copy",
            "Copy command",
            MenuItem::Copy,
            has_command,
        ),
        (
            "task-menu-definition",
            "Open definition",
            MenuItem::Definition,
            true,
        ),
        (
            "task-menu-pin",
            if pinned { "Unpin" } else { "Pin" },
            MenuItem::Pin,
            true,
        ),
    ];
    let mut list = div()
        .id("task-menu")
        .w(size(220.))
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_POPOVER))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND));
    for (n, (element_id, label, item, enabled)) in items.into_iter().enumerate() {
        if n == 2 {
            list = list.child(
                div()
                    .h(px(1.))
                    .my(size(theme::SPACE_4))
                    .bg(color(theme::BORDER_STRONG)),
            );
        }
        let key = key.clone();
        list = list.child(
            menu_item(element_id.into(), label.into(), false)
                .map(|this| {
                    if enabled {
                        this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.tasks.menu = None;
                            this.run_task_menu_item(&key, item, window, cx);
                            cx.notify();
                        }))
                    } else {
                        this.opacity(theme::DISABLED_OPACITY).cursor_default()
                    }
                })
                .test_support(),
        );
    }
    let close = |this: &mut Shell, cx: &mut Context<Shell>| {
        this.tasks.menu = None;
        cx.notify();
    };
    Some(
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("task-menu-backdrop")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| close(this, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, cx| close(this, cx)),
                    )
                    .test_support(),
            )
            .child(deferred(anchored().position(at).child(list.test_support())))
            .into_any_element(),
    )
}

/// An item of a task's More menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuItem {
    NewTerminal,
    ActiveTerminal,
    Copy,
    Definition,
    Pin,
}

/// The view: title row, filter, the runs, the tree and the footer.
pub fn render(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let filtering = shell.tasks.filter.is_some();
    let actions = vec![
        icon_button(
            "tasks-filter".into(),
            "Filter tasks",
            "Filter tasks",
            Codicon::Filter,
            15.,
            if filtering {
                theme::FOREGROUND_BRIGHT
            } else {
                theme::MUTED
            },
            true,
        )
        .on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_task_filter(window, cx)),
        )
        .test_support()
        .into_any_element(),
        icon_button(
            "tasks-refresh".into(),
            "Refresh",
            "Refresh: read the task files again",
            Codicon::Refresh,
            14.,
            theme::MUTED,
            true,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.refresh_tasks(window, cx)))
        .test_support()
        .into_any_element(),
        icon_button(
            "tasks-collapse".into(),
            "Collapse All",
            "Collapse All",
            Codicon::CollapseAll,
            14.,
            theme::MUTED,
            true,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.collapse_all_tasks(cx)))
        .test_support()
        .into_any_element(),
    ];
    let filter = shell.tasks.filter.as_ref().map(|(input, _)| {
        div()
            .flex_shrink_0()
            .px(size(theme::SPACE_10))
            .pb(size(theme::SPACE_6))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.toggle_task_filter(window, cx);
                }
            }))
            .child(
                div()
                    .id("tasks-filter-field")
                    .h(size(theme::SEARCH_INPUT_HEIGHT))
                    .flex()
                    .items_center()
                    .pl(size(theme::SPACE_7))
                    .rounded(size(theme::RADIUS_FIELD))
                    .border_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .bg(color(theme::SUNKEN))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(
                        Input::new(input)
                            .appearance(false)
                            .px_0()
                            .text_size(theme::text(theme::TEXT_BASE)),
                    )
                    .test_support(),
            )
    });
    let recent = recent_section(shell, cx);
    let rows = tree(shell, cx);
    div()
        .id("tasks-view")
        .track_focus(&shell.tasks.focus)
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            this.task_key(&event.keystroke.key, window, cx)
        }))
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(sidebar::title_row("Tasks", actions))
        .children(filter)
        .child(
            div()
                .id("tasks-list")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(&shell.tasks.scroll)
                .role(Role::Tree)
                .aria_label("Tasks")
                .children(recent)
                .children(rows)
                .test_support(),
        )
        .child(
            div()
                .id("tasks-footer")
                .flex_shrink_0()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_8))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .text_size(theme::text(theme::TEXT_XS))
                .text_color(color(theme::MUTED))
                .aria_label(FOOTER)
                .child(FOOTER)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
pub(crate) mod tests {
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use coris_project::FsEvent;
    use coris_terminal::Terminal;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::{CenterTab, RightTab};

    /// A Rust folder: Cargo with a binary and an alias, and a justfile whose
    /// recipes are what the tests run.
    pub(crate) fn rust_project(proj: &Path) {
        write(proj, "Cargo.toml", "[package]\nname = \"api\"\n");
        write(proj, "src/main.rs", "fn main() {}\n");
        write(proj, ".cargo/config.toml", "[alias]\nci = \"xtask ci\"\n");
        write(
            proj,
            "justfile",
            "pass:\n    exit 0\nfail:\n    echo boom; exit 101\nslow:\n    sleep 30\nlate:\n    sleep 0.3; exit 3\n",
        );
    }

    /// Runs a task's command with `/bin/sh -c`, whatever shell the machine
    /// has, and `just <recipe>` as the recipe's own line.
    pub(crate) fn use_sh(cx: &mut TestAppContext, o: &Opened) {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = Rc::new(|mut command, size, palette, notify| {
                    let script = match command.args.last().map(String::as_str) {
                        Some("just pass") => "exit 0".to_string(),
                        Some("just fail") => "echo boom; exit 101".to_string(),
                        Some("just slow") => "sleep 30".to_string(),
                        Some("just late") => "sleep 0.3; exit 3".to_string(),
                        other => other.unwrap_or_default().to_string(),
                    };
                    command.program = Some("/bin/sh".into());
                    command.args = vec!["-c".into(), script];
                    Terminal::spawn(command, size, palette, notify)
                })
            })
        });
    }

    pub(crate) fn trust(cx: &mut TestAppContext, o: &Opened) {
        let proj = o.proj();
        cx.update(|cx| o.shell.read(cx).state.set_trusted(&proj, true).unwrap());
    }

    /// The Tasks view of a trusted Rust folder, with `/bin/sh` as the shell.
    pub(crate) fn open_tasks(cx: &mut TestAppContext) -> Opened {
        let o = open_proj(cx, rust_project);
        use_sh(cx, &o);
        trust(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        o
    }

    /// Polls (with the real threads running) until `cond` holds.
    pub(crate) fn wait_until(
        cx: &mut TestAppContext,
        what: &str,
        cond: impl Fn(&mut TestAppContext) -> bool,
    ) {
        let start = Instant::now();
        loop {
            cx.run_until_parked();
            if cond(cx) {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "timed out waiting for {what}"
            );
            std::thread::sleep(Duration::from_millis(10));
            cx.executor().advance_clock(Duration::from_millis(10));
        }
    }

    pub(crate) fn states(cx: &mut TestAppContext, o: &Opened) -> Vec<RunState> {
        cx.update(|cx| {
            let runs = &o.shell.read(cx).tasks.runs;
            runs.runs().iter().map(|r| r.state).collect()
        })
    }

    pub(crate) fn wait_ended(cx: &mut TestAppContext, o: &Opened) {
        let shell = o.shell.clone();
        wait_until(cx, "the task to end", move |cx| {
            cx.update(|cx| shell.read(cx).tasks.runs.running().next().is_none())
        });
    }

    fn terminals(cx: &mut TestAppContext, o: &Opened) -> usize {
        cx.update(|cx| o.shell.read(cx).terminals.tabs.len())
    }

    #[gpui_kit::test]
    fn the_tasks_icon_follows_source_control_and_opens_the_view(cx: &mut TestAppContext) {
        let o = open_proj(cx, rust_project);
        cx.run_until_parked();
        let (scm, tasks, timeline) = with(cx, o.window, |window, _| {
            let x = |id: &'static str| window.find(id).bounds().origin.x;
            (
                x("right-tab-Changes"),
                x("right-tab-Tasks"),
                x("right-tab-Timeline"),
            )
        });
        assert!(scm < tasks && tasks < timeline);
        click(cx, o.window, "right-tab-Tasks");
        assert_eq!(cx.update(|cx| o.shell.read(cx).right), RightTab::Tasks);
        for id in [
            "tasks-view",
            "tasks-filter",
            "tasks-refresh",
            "tasks-collapse",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert_eq!(label(cx, o.window, "tasks-footer"), FOOTER);
        // The view is restored with the workspace's layout.
        let key = cx.update(|cx| o.shell.read(cx).workspace.key().unwrap());
        let saved = cx.update(|cx| o.shell.read(cx).state.load_layout(&key).unwrap().unwrap());
        assert_eq!(saved.right_tab, coris_workspace::LayoutTab::Tasks);
    }

    #[gpui_kit::test]
    fn the_tree_lists_folder_sources_and_tasks_without_running_anything(cx: &mut TestAppContext) {
        let o = open_proj(cx, rust_project);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        assert_eq!(label(cx, o.window, "tasks-folder-proj"), "proj Rust");
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Cargo"),
            "Cargo Cargo.toml"
        );
        assert!(present(cx, o.window, "tasks-source-proj/justfile"));
        for (id, text) in [
            ("task-proj/Cargo.toml/build", "build cargo build"),
            ("task-proj/Cargo.toml/test", "test cargo test"),
            (
                "task-proj/Cargo.toml/clippy",
                "clippy cargo clippy --all-targets",
            ),
            (
                "task-proj/Cargo.toml/run api",
                "run api cargo run --bin api",
            ),
            ("task-proj/Cargo.toml/ci", "ci alias \u{b7} xtask ci"),
            ("task-proj/justfile/fail", "fail echo boom; exit 101"),
        ] {
            assert_eq!(label(cx, o.window, id), text);
        }
        // The three actions of a row.
        for action in ["task-run-", "task-send-", "task-more-"] {
            assert!(present(
                cx,
                o.window,
                &format!("{action}proj/Cargo.toml/test")
            ));
        }
        // Nothing ran: no terminal, no run, no section for runs.
        assert_eq!(terminals(cx, &o), 0);
        assert!(states(cx, &o).is_empty());
        assert!(!present(cx, o.window, "tasks-recent"));
    }

    #[gpui_kit::test]
    fn a_folder_without_sources_and_a_file_that_does_not_parse_say_so(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "README.md", "hi\n"));
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        assert_eq!(
            label(cx, o.window, "tasks-folder-proj"),
            "proj No tasks found"
        );

        let o = open_proj(cx, |proj| {
            write(proj, "package.json", "{ \"scripts\": {\n");
            write(proj, "Makefile", "build:\n\techo build\n");
        });
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/npm scripts"),
            "npm scripts Could not read package.json"
        );
        assert!(present(cx, o.window, "task-proj/Makefile/build"));
    }

    #[gpui_kit::test]
    fn an_untrusted_folder_asks_before_its_first_task_runs(cx: &mut TestAppContext) {
        let o = open_proj(cx, rust_project);
        use_sh(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        click(cx, o.window, "task-run-proj/justfile/pass");
        assert!(present(cx, o.window, "dialog"));
        assert!(present(cx, o.window, "brings-list"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(terminals(cx, &o), 0);
        assert!(states(cx, &o).is_empty());

        click(cx, o.window, "task-run-proj/justfile/pass");
        click(cx, o.window, "dialog-confirm");
        assert_eq!(terminals(cx, &o), 1);
        assert_eq!(states(cx, &o).len(), 1);
        let proj = o.proj();
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj).unwrap()));
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Terminal);
        // The next run does not ask.
        click(cx, o.window, "task-run-proj/justfile/pass");
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(terminals(cx, &o), 2);
    }

    #[gpui_kit::test]
    fn run_starts_the_command_through_the_shell_in_the_sources_directory(cx: &mut TestAppContext) {
        let o = open_proj(cx, rust_project);
        trust(cx, &o);
        // Records what the terminal was asked to run, then runs `true`.
        let seen = Rc::new(std::cell::RefCell::new(None));
        let record = seen.clone();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = Rc::new(move |mut command, size, palette, notify| {
                    *record.borrow_mut() = Some((command.args.clone(), command.cwd.clone()));
                    command.program = Some("/bin/sh".into());
                    command.args = vec!["-c".into(), "exit 0".into()];
                    Terminal::spawn(command, size, palette, notify)
                })
            })
        });
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        // Enter on the selected row is Run in terminal.
        click(cx, o.window, "task-proj/Cargo.toml/test");
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        let (args, cwd) = seen.borrow().clone().expect("a terminal was started");
        assert_eq!(
            args[args.len() - 2..],
            ["-c".to_string(), "cargo test".to_string()]
        );
        assert_eq!(cwd, Some(o.proj()));
        assert!(present(cx, o.window, "tasks-recent"));
        let row = label(cx, o.window, "run-1");
        assert!(row.starts_with("test proj"), "{row}");
    }

    #[gpui_kit::test]
    fn a_passing_run_shows_a_check_and_keeps_its_terminal(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "task-run-proj/justfile/pass");
        wait_ended(cx, &o);
        assert!(matches!(states(cx, &o)[..], [RunState::Passed { .. }]));
        let row = label(cx, o.window, "run-1");
        assert!(row.contains('\u{2713}'), "{row}");
        // Unlike a shell that ends with 0, the task's terminal stays, with a
        // last line saying how it ended.
        assert_eq!(terminals(cx, &o), 1);
        let line = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.terminals.tabs[0].pane.read(cx).exit_line()
        });
        assert_eq!(line.as_deref(), Some("Task finished in 0s"));
        assert!(!present(cx, o.window, "run-send-1"));
    }

    #[gpui_kit::test]
    fn a_failing_run_shows_its_exit_code_and_send_to_agent(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        assert!(matches!(
            states(cx, &o)[..],
            [RunState::Failed { code: 101, .. }]
        ));
        let row = label(cx, o.window, "run-1");
        assert!(row.ends_with("exit 101"), "{row}");
        assert!(present(cx, o.window, "run-send-1"));
        let output = cx.update(|cx| o.shell.read(cx).tasks.runs.runs()[0].output.clone());
        assert!(output.unwrap().contains("boom"));
        let line = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.terminals.tabs[0].pane.read(cx).exit_line()
        });
        assert_eq!(
            line.as_deref(),
            Some("Task failed with exit code 101 after 0s")
        );
    }

    #[gpui_kit::test]
    fn stop_ends_a_running_task(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "task-run-proj/justfile/slow");
        assert_eq!(states(cx, &o), [RunState::Running]);
        assert!(present(cx, o.window, "run-stop-1"));
        click(cx, o.window, "run-stop-1");
        wait_ended(cx, &o);
        assert!(matches!(states(cx, &o)[..], [RunState::Stopped { .. }]));
        assert!(label(cx, o.window, "run-1").ends_with("stopped"));
        assert!(!present(cx, o.window, "run-stop-1"));
    }

    #[gpui_kit::test]
    fn a_run_row_shows_its_terminal_and_offers_run_again_once_it_is_closed(
        cx: &mut TestAppContext,
    ) {
        let o = open_tasks(cx);
        click(cx, o.window, "task-run-proj/justfile/pass");
        wait_ended(cx, &o);
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        // Twice the same task is two rows and two terminals.
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        assert_eq!(terminals(cx, &o), 3);
        assert_eq!(states(cx, &o).len(), 3);

        let first = cx.update(|cx| o.shell.read(cx).terminals.tabs[0].id);
        click(cx, o.window, "center-tab-Chat");
        click(cx, o.window, "run-1");
        let (center, active) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            (shell.center, shell.terminals.active)
        });
        assert_eq!((center, active), (CenterTab::Terminal, Some(first)));

        assert!(!present(cx, o.window, "run-again-1"));
        cx.update_window(o.window.into(), |_, window, cx| {
            o.shell
                .update(cx, |s, cx| s.request_close_terminal(first, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
        assert!(present(cx, o.window, "run-again-1"));
        click(cx, o.window, "run-again-1");
        assert_eq!(states(cx, &o).len(), 4);
    }

    #[gpui_kit::test]
    fn ten_finished_runs_are_listed(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        for _ in 0..11 {
            click(cx, o.window, "task-run-proj/justfile/pass");
            wait_ended(cx, &o);
        }
        assert_eq!(states(cx, &o).len(), 10);
        assert!(!present(cx, o.window, "run-1"));
        assert!(present(cx, o.window, "run-2") && present(cx, o.window, "run-11"));
    }

    // User Story 3: failures and the session's agent.

    use coris_agent::testing::{Script, Step};
    use coris_agent::{Entry, SessionId, SessionState, SessionWorkdir};

    use crate::agent_sessions::window_tests as agent;

    fn script() -> Script {
        Script::new()
            .on_prompt("hold", vec![Step::say("a1", &["one"]), Step::WaitCancel])
            .on_prompt("*", vec![Step::say("", &["ok"])])
    }

    /// The Tasks view of a folder with an idle session of the fake agent.
    fn open_with_session(cx: &mut TestAppContext) -> (Opened, SessionId) {
        let o = agent::open_with(cx, script(), "", rust_project);
        use_sh(cx, &o);
        let id = agent::start(cx, &o, "");
        agent::wait_idle(cx, &o, &id);
        click(cx, o.window, "right-tab-Tasks");
        (o, id)
    }

    fn user_texts(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> Vec<String> {
        agent::entries(cx, o, id)
            .into_iter()
            .filter_map(|e| match e {
                Entry::User { message, .. } => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn composer_text(cx: &mut TestAppContext, o: &Opened, id: &SessionId) -> String {
        let agents = agent::agents(cx, o);
        cx.update(|cx| {
            let composer = &agents.read(cx).session(id).unwrap().composer;
            composer.read(cx).value().to_string()
        })
    }

    const FAILURE: &str = "`just fail` failed with exit code 101 in proj:";

    #[gpui_kit::test]
    fn run_and_send_failures_sends_a_failed_run_and_nothing_for_a_passing_one(
        cx: &mut TestAppContext,
    ) {
        let (o, id) = open_with_session(cx);
        click(cx, o.window, "task-send-proj/justfile/fail");
        wait_ended(cx, &o);
        agent::wait_until(cx, "the failure to be sent", |cx| {
            user_texts(cx, &o, &id).len() == 1
        });
        let sent = &user_texts(cx, &o, &id)[0];
        assert!(sent.starts_with(FAILURE), "{sent}");
        assert!(sent.contains("boom") && sent.ends_with("```"), "{sent}");
        agent::wait_idle(cx, &o, &id);

        click(cx, o.window, "task-send-proj/justfile/pass");
        wait_ended(cx, &o);
        // Plain Run of a failing task sends nothing either.
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        assert_eq!(user_texts(cx, &o, &id).len(), 1);
    }

    #[gpui_kit::test]
    fn a_failure_for_a_session_in_a_turn_joins_its_queue(cx: &mut TestAppContext) {
        let (o, id) = open_with_session(cx);
        let agents = agent::agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.send(&id, "hold".into(), cx).unwrap()));
        agent::wait_until(cx, "the turn to run", |cx| {
            agent::state(cx, &o, &id) == SessionState::Running
        });
        click(cx, o.window, "task-send-proj/justfile/fail");
        wait_ended(cx, &o);
        let queued: Vec<String> = cx.update(|cx| {
            let queue = &agents.read(cx).session(&id).unwrap().info.queue;
            queue
                .rows()
                .iter()
                .map(|r| r.message.text.clone())
                .collect()
        });
        assert_eq!(queued.len(), 1);
        assert!(queued[0].starts_with(FAILURE), "{}", queued[0]);
        // Not sent as a second prompt during the turn.
        assert_eq!(user_texts(cx, &o, &id), ["hold"]);
        cx.update(|cx| agents.read(cx).cancel(&id));
    }

    #[gpui_kit::test]
    fn send_to_agent_fills_the_composer_after_the_draft_and_sends_nothing(cx: &mut TestAppContext) {
        let (o, id) = open_with_session(cx);
        let agents = agent::agents(cx, &o);
        let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
        with(cx, o.window, |window, cx| {
            composer.update(cx, |c, cx| c.set_value("look at this", window, cx))
        });
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Terminal);
        click(cx, o.window, "run-send-1");
        let text = composer_text(cx, &o, &id);
        assert!(
            text.starts_with(&format!("look at this\n\n{FAILURE}")),
            "{text}"
        );
        assert!(text.contains("boom"));
        assert!(user_texts(cx, &o, &id).is_empty());
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Chat);
        // An empty composer takes the message alone.
        with(cx, o.window, |window, cx| {
            composer.update(cx, |c, cx| c.set_value("", window, cx))
        });
        click(cx, o.window, "run-send-1");
        assert!(composer_text(cx, &o, &id).starts_with(FAILURE));
    }

    #[gpui_kit::test]
    fn without_a_session_for_the_folder_the_send_actions_do_nothing(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "task-send-proj/justfile/fail");
        assert!(states(cx, &o).is_empty());
        click(cx, o.window, "task-run-proj/justfile/fail");
        wait_ended(cx, &o);
        click(cx, o.window, "run-send-1");
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Terminal);
        let target = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell.task_target(&o.proj(), cx)
        });
        assert!(target.is_none());
    }

    #[gpui_kit::test]
    fn run_and_send_failures_runs_in_the_sessions_worktree(cx: &mut TestAppContext) {
        let (o, id) = open_with_session(cx);
        let tree = o.dir.path().join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        let agents = agent::agents(cx, &o);
        let set_worktree = |cx: &mut TestAppContext, worktree: std::path::PathBuf| {
            let project = o.proj();
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    a.session_mut(&id).unwrap().info.workdir = SessionWorkdir::Worktree {
                        project,
                        worktree,
                        branch: "agent/fix".into(),
                        base: "main".into(),
                    }
                })
            });
        };
        set_worktree(cx, tree.clone());
        click(cx, o.window, "task-send-proj/justfile/fail");
        wait_ended(cx, &o);
        let (dir, place) = cx.update(|cx| {
            let run = &o.shell.read(cx).tasks.runs.runs()[0];
            (run.dir.clone(), run.place.clone())
        });
        assert_eq!((dir, place.as_str()), (tree, "agent/fix"));
        agent::wait_until(cx, "the failure to be sent", |cx| {
            user_texts(cx, &o, &id).len() == 1
        });
        assert!(
            user_texts(cx, &o, &id)[0]
                .starts_with("`just fail` failed with exit code 101 in agent/fix:")
        );
        // Plain Run stays in the folder.
        click(cx, o.window, "task-run-proj/justfile/pass");
        wait_ended(cx, &o);
        let dir = cx.update(|cx| o.shell.read(cx).tasks.runs.runs()[0].dir.clone());
        assert_eq!(dir, o.proj());

        // A worktree that lacks the source's directory runs nothing.
        agent::wait_idle(cx, &o, &id);
        set_worktree(cx, o.dir.path().join("gone"));
        click(cx, o.window, "task-send-proj/justfile/fail");
        assert_eq!(states(cx, &o).len(), 2);
    }

    #[gpui_kit::test]
    fn a_session_marked_done_while_the_task_runs_is_sent_nothing(cx: &mut TestAppContext) {
        let (o, id) = open_with_session(cx);
        click(cx, o.window, "task-send-proj/justfile/late");
        assert_eq!(states(cx, &o), [RunState::Running]);
        let agents = agent::agents(cx, &o);
        cx.update(|cx| agents.update(cx, |a, cx| a.mark_done(&id, cx)));
        wait_ended(cx, &o);
        assert!(matches!(
            states(cx, &o)[..],
            [RunState::Failed { code: 3, .. }]
        ));
        cx.run_until_parked();
        assert!(user_texts(cx, &o, &id).is_empty());
    }
    fn saved_layout(cx: &mut TestAppContext, o: &Opened) -> coris_workspace::Layout {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let key = shell.workspace.key().unwrap();
            shell.state.load_layout(&key).unwrap().unwrap()
        })
    }

    fn more(cx: &mut TestAppContext, o: &Opened, task: &str, item: &str) {
        click(cx, o.window, &format!("task-more-{task}"));
        click(cx, o.window, item);
    }

    #[gpui_kit::test]
    fn filter_narrows_the_tree_and_escape_clears_it(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "tasks-filter");
        assert!(present(cx, o.window, "tasks-filter-field"));
        with(cx, o.window, |window, cx| window.input("pas", cx));
        cx.run_until_parked();
        assert!(present(cx, o.window, "task-proj/justfile/pass"));
        assert!(!present(cx, o.window, "task-proj/justfile/fail"));
        assert!(!present(cx, o.window, "task-proj/Cargo.toml/test"));
        with(cx, o.window, |window, cx| window.press("escape", cx));
        cx.run_until_parked();
        assert!(!present(cx, o.window, "tasks-filter-field"));
        assert!(present(cx, o.window, "task-proj/justfile/fail"));
    }

    #[gpui_kit::test]
    fn a_source_edited_on_disk_is_listed_again(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        assert!(!present(cx, o.window, "task-proj/justfile/extra"));
        write(
            &o.proj(),
            "justfile",
            "pass:\n    exit 0\nextra:\n    exit 0\n",
        );
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(o.proj()));
        let window = o.window;
        wait_until(cx, "the new listing", move |cx| {
            cx.executor().advance_clock(Duration::from_millis(300));
            present(cx, window, "task-proj/justfile/extra")
        });
        assert!(!present(cx, o.window, "task-proj/justfile/fail"));
    }

    #[gpui_kit::test]
    fn collapse_all_closes_every_folder_and_is_saved(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        click(cx, o.window, "tasks-collapse");
        assert!(present(cx, o.window, "tasks-folder-proj"));
        assert!(!present(cx, o.window, "tasks-source-proj/Cargo"));
        let layout = saved_layout(cx, &o);
        assert_eq!(layout.collapsed_tasks, [folder_key(&o.proj())]);
        // The saved layout brings the collapsed folder back.
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.tasks.collapsed.clear();
                s.restore_tasks(&layout);
            })
        });
        cx.run_until_parked();
        assert!(!present(cx, o.window, "tasks-source-proj/Cargo"));
    }

    #[gpui_kit::test]
    fn the_more_menu_copies_the_command_and_opens_the_definition(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        more(cx, &o, "proj/Cargo.toml/test", "task-menu-copy");
        let text = cx.update(|cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(text.as_deref(), Some("cargo test"));
        assert!(!present(cx, o.window, "task-menu-copy"), "the menu closed");
        more(cx, &o, "proj/justfile/fail", "task-menu-definition");
        let path = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.active_doc().expect("a file is shown");
            shell.editors.read(cx).doc(doc).unwrap().path.clone()
        });
        assert_eq!(path, o.proj().join("justfile"));
    }

    #[gpui_kit::test]
    fn a_pinned_task_stays_on_top_and_is_saved_until_unpinned(cx: &mut TestAppContext) {
        let o = open_tasks(cx);
        assert!(!present(cx, o.window, "tasks-recent"));
        more(cx, &o, "proj/justfile/pass", "task-menu-pin");
        assert!(present(cx, o.window, "task-pinned-proj/justfile/pass"));
        let layout = saved_layout(cx, &o);
        assert_eq!(layout.pinned_tasks.len(), 1);
        assert_eq!(layout.pinned_tasks[0].name, "pass");
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.tasks.pins.clear();
                s.restore_tasks(&layout);
            })
        });
        cx.run_until_parked();
        assert!(present(cx, o.window, "task-pinned-proj/justfile/pass"));
        // The pinned row runs the task, and then the run stands for it.
        click(cx, o.window, "task-run-pinned-proj/justfile/pass");
        wait_ended(cx, &o);
        assert!(!present(cx, o.window, "task-pinned-proj/justfile/pass"));
        assert!(present(cx, o.window, "run-1"));
        more(cx, &o, "proj/justfile/pass", "task-menu-pin");
        assert!(saved_layout(cx, &o).pinned_tasks.is_empty());
    }

    fn available(cx: &mut TestAppContext, o: &Opened) -> [bool; 4] {
        use crate::menus::{RunLastTask, RunTask, ShowRunningTasks, StopTask};
        cx.run_until_parked();
        with(cx, o.window, |w, cx| {
            [
                w.is_action_available(&RunTask, cx),
                w.is_action_available(&RunLastTask, cx),
                w.is_action_available(&ShowRunningTasks, cx),
                w.is_action_available(&StopTask, cx),
            ]
        })
    }

    #[gpui_kit::test]
    fn the_terminal_menus_task_items_need_something_to_act_on(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "notes.txt", ""));
        assert_eq!(available(cx, &o), [false; 4]);
        let o = open_tasks(cx);
        assert_eq!(available(cx, &o), [true, false, false, false]);
        click(cx, o.window, "task-run-proj/justfile/slow");
        assert_eq!(available(cx, &o), [true, true, true, true]);
        click(cx, o.window, "run-stop-1");
        wait_ended(cx, &o);
        assert_eq!(available(cx, &o), [true, true, false, false]);
        // Run Last Task runs the task again.
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::menus::RunLastTask), cx)
        });
        cx.run_until_parked();
        assert_eq!(states(cx, &o).len(), 2);
        assert_eq!(available(cx, &o), [true, true, true, true]);
        click(cx, o.window, "run-stop-2");
        wait_ended(cx, &o);
    }

    #[gpui_kit::test]
    fn run_task_and_stop_task_pick_from_the_quick_pick(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| write(proj, "justfile", "slow:\n    sleep 30\n"));
        use_sh(cx, &o);
        trust(cx, &o);
        cx.run_until_parked();
        let commands = cx.update(|cx| o.shell.read(cx).task_commands());
        let titles: Vec<_> = commands.iter().map(|(_, title)| title.as_str()).collect();
        assert_eq!(titles, ["Run Task: proj \u{203a} justfile \u{203a} slow"]);
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::menus::RunTask), cx)
        });
        cx.run_until_parked();
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(matches!(states(cx, &o)[..], [RunState::Running]));
        let titles: Vec<_> = cx
            .update(|cx| o.shell.read(cx).task_commands())
            .into_iter()
            .map(|(_, title)| title)
            .collect();
        assert_eq!(
            titles[1..],
            [
                "Show Running Task: proj \u{203a} slow",
                "Stop Task: proj \u{203a} slow"
            ]
        );
        with(cx, o.window, |w, cx| {
            w.dispatch_action(Box::new(crate::menus::StopTask), cx)
        });
        cx.run_until_parked();
        with(cx, o.window, |window, cx| window.press("enter", cx));
        wait_ended(cx, &o);
        assert!(matches!(states(cx, &o)[..], [RunState::Stopped { .. }]));
    }
    /// A folder with the sources of User Story 4.
    fn other_project(proj: &Path) {
        write(
            proj,
            "Taskfile.yml",
            "tasks:\n  gen:\n    cmds: [go generate]\n",
        );
        write(proj, "compose.yaml", "services:\n  db: {}\n  web: {}\n");
        write(
            proj,
            "deno.json",
            "{ \"tasks\": { \"dev\": \"deno run main.ts\" } }\n",
        );
        write(
            proj,
            "pyproject.toml",
            "[project.scripts]\napp = \"app:main\"\n",
        );
        write(
            proj,
            "composer.json",
            "{ \"scripts\": { \"test\": \"phpunit\" } }\n",
        );
        write(proj, "build.gradle", "plugins { id 'java' }\n");
        write(proj, "Rakefile", "task :spec\n");
        write(proj, "envs/dev/main.tf", "");
    }

    /// Stubs of `gradle` (which notes each run) and `docker` as the only
    /// programs Refresh finds; `rake` is missing.
    #[cfg(unix)]
    fn use_stub_tools(cx: &mut TestAppContext, o: &Opened) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let bin = o.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let ran = o.dir.path().join("gradle-ran");
        let gradle = format!(
            "#!/bin/sh\necho run >> {}\necho 'Build tasks'\necho '-----------'\necho 'build - Builds it'\n",
            ran.display()
        );
        for (name, script) in [
            ("gradle", gradle.as_str()),
            ("docker", "#!/bin/sh\necho db\n"),
        ] {
            let path = bin.join(name);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.tasks.tool_environment =
                    Arc::new(move || vec![("PATH".into(), bin.clone().into_os_string())]);
            })
        });
        ran
    }

    #[gpui_kit::test]
    fn the_other_sources_list_and_gradle_waits_for_refresh(cx: &mut TestAppContext) {
        let o = open_proj(cx, other_project);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        for id in [
            "task-proj/Taskfile.yml/gen",
            "task-proj/compose.yaml/db",
            "task-proj/compose.yaml/web",
            "task-proj/deno.json/dev",
            "task-proj/pyproject.toml/app",
            "task-proj/composer.json/test",
            "tasks-source-proj/Terraform envs/dev",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Gradle"),
            "Gradle Press Refresh to list"
        );
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Compose"),
            "Compose compose.yaml"
        );
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn refresh_in_an_untrusted_folder_asks_and_cancel_runs_no_tool(cx: &mut TestAppContext) {
        let o = open_proj(cx, other_project);
        let ran = use_stub_tools(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        click(cx, o.window, "tasks-refresh");
        assert!(present(cx, o.window, "dialog"));
        assert!(present(cx, o.window, "brings-list"));
        click(cx, o.window, "dialog-cancel");
        let shell = o.shell.clone();
        wait_until(cx, "the refresh to end", move |cx| {
            cx.update(|cx| !shell.read(cx).tasks.compose_up.is_empty())
        });
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Gradle"),
            "Gradle Press Refresh to list"
        );
        assert!(!ran.exists(), "the build tool ran in a folder not trusted");
        let proj = o.proj();
        assert!(!cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj).unwrap()));
        // Trust and continue lists it.
        click(cx, o.window, "tasks-refresh");
        click(cx, o.window, "dialog-confirm");
        let window = o.window;
        wait_until(cx, "Gradle's tasks", move |cx| {
            present(cx, window, "task-proj/build.gradle/build")
        });
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj).unwrap()));
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn refresh_lists_with_the_tool_and_later_from_the_cache(cx: &mut TestAppContext) {
        let o = open_proj(cx, other_project);
        let ran = use_stub_tools(cx, &o);
        trust(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        click(cx, o.window, "tasks-refresh");
        assert!(!present(cx, o.window, "dialog"));
        let window = o.window;
        wait_until(cx, "Gradle's tasks", move |cx| {
            present(cx, window, "task-proj/build.gradle/build")
        });
        assert_eq!(
            label(cx, o.window, "task-proj/build.gradle/build"),
            "build Builds it"
        );
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Gradle"),
            "Gradle build.gradle"
        );
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Compose"),
            "Compose 1 of 2 up"
        );
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Rake"),
            "Rake rake not found"
        );
        let runs = || std::fs::read_to_string(&ran).unwrap().lines().count();
        assert_eq!(runs(), 1);

        // Another start of the same workspace lists from the cache.
        let state = cx.update(|cx| o.shell.read(cx).state.clone());
        let boot = crate::Boot::for_test_sharing(
            coris_workspace::Workspace::single(o.proj()),
            &o.dir.path().join("user"),
            state,
        );
        let (_, again) =
            crate::tests::open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        let second = again.clone();
        wait_until(cx, "the second listing", move |cx| {
            cx.update(|cx| !second.read(cx).tasks.folders.is_empty())
        });
        let listed = cx.update(|cx| {
            let folders = &again.read(cx).tasks.folders;
            let gradle = folders[0]
                .sources
                .iter()
                .find(|s| s.label == "Gradle")
                .unwrap();
            (gradle.state.clone(), gradle.tasks[0].command.clone())
        });
        assert_eq!(listed, (SourceState::Listed, "gradle build".to_string()));
        assert_eq!(runs(), 1, "the tool ran again");

        // The build file changed since: the list may be out of date.
        let file = std::fs::File::options()
            .write(true)
            .open(o.proj().join("build.gradle"))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(60))
            .unwrap();
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(o.proj()));
        wait_until(cx, "the stale note", move |cx| {
            cx.executor().advance_clock(Duration::from_millis(300));
            label(cx, window, "tasks-source-proj/Gradle") == "Gradle May be out of date"
        });
        assert!(present(cx, o.window, "task-proj/build.gradle/build"));
        assert_eq!(runs(), 1);
    }

    #[gpui_kit::test]
    fn terraform_apply_runs_only_after_it_is_confirmed(cx: &mut TestAppContext) {
        let o = open_proj(cx, other_project);
        trust(cx, &o);
        let seen = Rc::new(std::cell::RefCell::new(None));
        let record = seen.clone();
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = Rc::new(move |mut command, size, palette, notify| {
                    *record.borrow_mut() = Some((command.args.clone(), command.cwd.clone()));
                    command.program = Some("/bin/sh".into());
                    command.args = vec!["-c".into(), "exit 0".into()];
                    Terminal::spawn(command, size, palette, notify)
                })
            })
        });
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        assert_eq!(
            label(cx, o.window, "task-proj/envs/dev/main.tf/apply"),
            "apply terraform apply \u{b7} asks first"
        );
        click(cx, o.window, "task-run-proj/envs/dev/main.tf/apply");
        assert!(present(cx, o.window, "dialog"));
        click(cx, o.window, "dialog-cancel");
        assert!(states(cx, &o).is_empty() && seen.borrow().is_none());
        // Enter on the row asks as well, and Run runs it in its directory.
        click(cx, o.window, "task-proj/envs/dev/main.tf/apply");
        with(cx, o.window, |window, cx| window.press("enter", cx));
        cx.run_until_parked();
        assert!(states(cx, &o).is_empty());
        click(cx, o.window, "dialog-confirm");
        let (args, cwd) = seen.borrow().clone().expect("a terminal was started");
        assert_eq!(args.last().map(String::as_str), Some("terraform apply"));
        assert_eq!(cwd, Some(o.proj().join("envs/dev")));
        wait_ended(cx, &o);
        // A plan does not ask.
        click(cx, o.window, "task-run-proj/envs/dev/main.tf/plan");
        assert!(!present(cx, o.window, "dialog"));
        assert_eq!(states(cx, &o).len(), 2);
        wait_ended(cx, &o);
    }

    /// A repository with a linked worktree beside it, whose justfile has a
    /// recipe the folder's does not.
    pub(crate) fn project_with_worktree(proj: &Path) {
        use crate::agent_sessions::window_tests::git;
        rust_project(proj);
        git(proj, &["init", "-q", "-b", "main"]);
        git(proj, &["add", "."]);
        git(proj, &["commit", "-q", "-m", "first"]);
        git(proj, &["worktree", "add", "-q", "-b", "fix", "../proj-fix"]);
        let tree = proj.parent().unwrap().join("proj-fix");
        write(&tree, "justfile", "pass:\n    exit 0\nextra:\n    exit 0\n");
    }

    #[gpui_kit::test]
    fn a_linked_worktree_lists_its_own_tasks_and_runs_them_in_place(cx: &mut TestAppContext) {
        let o = open_proj(cx, project_with_worktree);
        use_sh(cx, &o);
        let tree = std::fs::canonicalize(o.dir.path().join("proj-fix")).unwrap();
        let shell = o.shell.clone();
        wait_until(cx, "the worktree's listing", move |cx| {
            cx.update(|cx| shell.read(cx).tasks.folders.len() == 2)
        });
        click(cx, o.window, "right-tab-Tasks");
        let (folder, worktree) = with(cx, o.window, |window, _| {
            let y = |id: &'static str| window.find(id).bounds().origin.y;
            (y("tasks-folder-proj"), y("tasks-folder-proj-fix"))
        });
        assert!(folder < worktree, "the worktree follows its folder");
        // Each lists what its own files declare.
        assert!(present(cx, o.window, "task-proj-fix/justfile/extra"));
        assert!(!present(cx, o.window, "task-proj/justfile/extra"));
        assert!(present(cx, o.window, "task-proj/justfile/fail"));
        assert!(!present(cx, o.window, "task-proj-fix/justfile/fail"));

        // The worktree goes by its folder's trust, and runs in place.
        click(cx, o.window, "task-run-proj-fix/justfile/extra");
        assert!(present(cx, o.window, "dialog"));
        assert!(states(cx, &o).is_empty());
        click(cx, o.window, "dialog-confirm");
        let proj = o.proj();
        assert!(cx.update(|cx| o.shell.read(cx).state.is_trusted(&proj).unwrap()));
        wait_ended(cx, &o);
        let (dir, place) = cx.update(|cx| {
            let run = &o.shell.read(cx).tasks.runs.runs()[0];
            (run.dir.clone(), run.place.clone())
        });
        assert_eq!((dir, place.as_str()), (tree, "proj-fix"));
    }
}
