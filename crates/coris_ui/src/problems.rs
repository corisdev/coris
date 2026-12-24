//! The PROBLEMS panel under the editor (`019` User Story 3): every problem
//! of the active file's folder under its file, errors first, with a filter.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use coris_lsp::Registry;
use coris_lsp::diagnostics::{Diagnostic, Severity};
use coris_lsp::problem_list::{self, Kinds, Row};
use coris_project::problems::Filter;
use gpui_kit::component::input::{Input, InputEvent, InputState, Position};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement as _, KeyDownEvent, ParentElement as _, Pixels, Point,
    Role, ScrollStrategy, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, UniformListScrollHandle, Window, div, uniform_list,
};

use crate::Shell;
use crate::code_actions::any_fix;
use crate::editor::DocId;
use crate::graph_view::menu_item;
use crate::icons::{self, Codicon, codicon};
use crate::panels::{self, Side};
use crate::search::key;
use crate::tasks_panel::folder_name;
use crate::theme::{self, color, size};
use crate::timeline_panel::{menu_list, popup};
use crate::widgets::chip;
use crate::{search, sidebar};

/// The panel's state while open.
pub(crate) struct Problems {
    pub(crate) focus: gpui_kit::FocusHandle,
    /// The highlighted row, for the arrow keys and Enter; the first problem
    /// when `None`.
    pick: Option<usize>,
    /// The row under the mouse.
    hovered: Option<usize>,
    /// Whether the rows asked about have a fix; `None` until a server says.
    fixes: BTreeMap<FixKey, Option<bool>>,
    /// Where a run was whose number was clicked, and the file that was
    /// active then (`076`).
    pub(crate) of_run: Option<(PathBuf, Option<DocId>)>,
}

/// How the panel shows its list (US3.10 to 3.13), kept while it is closed.
pub(crate) struct ProblemsView {
    input: Entity<InputState>,
    _typed: Subscription,
    kinds: Kinds,
    active_only: bool,
    /// Without files.
    flat: bool,
    collapsed: BTreeSet<PathBuf>,
    /// The panel takes the place of the center.
    pub(crate) maximized: bool,
    /// Where the menu of the filter button is open.
    menu: Option<Point<Pixels>>,
    scroll: UniformListScrollHandle,
}

impl ProblemsView {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let hint = "Filter (e.g. text, **/*.ts, !**/node_modules/**)";
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let typed = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.problems_shown_anew(cx);
            }
        });
        Self {
            input,
            _typed: typed,
            kinds: Kinds::ALL,
            active_only: false,
            flat: false,
            collapsed: BTreeSet::new(),
            maximized: false,
            menu: None,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

/// What the panel lists now.
struct Listed {
    rows: Vec<Row>,
    /// The problems that pass the filter, those of collapsed files too, of
    /// how many.
    shown: usize,
    total: usize,
}

impl Listed {
    fn first_problem(&self) -> usize {
        let problem = |row: &Row| matches!(row, Row::Problem { .. });
        self.rows.iter().position(problem).unwrap_or(0)
    }
}

/// A problem in an open file: its place, and the file's diagnostics it is of.
type FixKey = (PathBuf, u64, usize, usize);

impl Shell {
    /// The status bar counts open or close the panel (US3.1).
    pub(crate) fn toggle_problems(&mut self, cx: &mut Context<Self>) {
        self.problems_view.maximized = false;
        self.problems = match self.problems.take() {
            Some(_) => None,
            None => Some(Problems {
                focus: cx.focus_handle(),
                pick: None,
                hovered: None,
                fixes: BTreeMap::new(),
                of_run: None,
            }),
        };
        cx.notify();
    }

    /// The View menu's Problems: opens the panel.
    pub(crate) fn show_problems(&mut self, cx: &mut Context<Self>) {
        if self.problems.is_none() {
            self.toggle_problems(cx);
        }
        self.ask_selected_fix(cx);
    }

    /// The number on a run's row: the problems of where it ran.
    pub(crate) fn show_run_problems(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        self.show_problems(cx);
        let doc = self.active_doc();
        if let Some(panel) = &mut self.problems {
            panel.pick = None;
            panel.of_run = Some((root, doc));
        }
        cx.notify();
    }

    fn listed_problems(&self, cx: &App) -> Listed {
        let view = &self.problems_view;
        let folder = self.problems_folder(cx);
        let mut problems = (folder.as_ref())
            .map(|f| self.lsp.read(cx).registry.problems(f))
            .unwrap_or_default();
        let total = problems.len();
        let filter = Filter::parse(&view.input.read(cx).value());
        let active = self.active_path(cx).filter(|_| view.active_only);
        problems.retain(|(path, d)| {
            let source = d.source.as_deref().unwrap_or_default();
            let code = d.code.as_deref().unwrap_or_default();
            view.kinds.shows(d.severity)
                && active.as_ref().is_none_or(|active| active == path)
                && filter.shows(inside(path, folder.as_deref()), &[&d.message, source, code])
        });
        let shown = problems.len();
        let rows = if view.flat {
            problem_list::flat(problems)
        } else {
            problem_list::by_file(problems, &view.collapsed)
        };
        Listed { rows, shown, total }
    }

    /// The list changed by the user's choice: its first problem is selected.
    fn problems_shown_anew(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.problems {
            panel.pick = None;
            panel.hovered = None;
        }
        self.problems_view
            .scroll
            .scroll_to_item(0, ScrollStrategy::Top);
        self.ask_selected_fix(cx);
        cx.notify();
    }

    fn clear_problem_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.problems_view;
        view.kinds = Kinds::ALL;
        view.active_only = false;
        let input = view.input.clone();
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.problems_shown_anew(cx);
    }

    fn toggle_problem_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let collapsed = &mut self.problems_view.collapsed;
        if !collapsed.remove(&path) {
            collapsed.insert(path);
        }
        cx.notify();
    }

    /// Collapses the files listed, or expands them when all are collapsed.
    fn toggle_all_problem_files(&mut self, cx: &mut Context<Self>) {
        let rows = self.listed_problems(cx).rows;
        let all = all_collapsed(&rows);
        for row in rows {
            if let Row::File { path, .. } = row {
                if all {
                    self.problems_view.collapsed.remove(&path);
                } else {
                    self.problems_view.collapsed.insert(path);
                }
            }
        }
        self.problems_shown_anew(cx);
    }

    fn toggle_problems_maximized(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.problems_view.maximized = !self.problems_view.maximized;
        // The center, which may have it, goes.
        if let Some(panel) = &self.problems {
            window.focus(&panel.focus, cx);
        }
        cx.notify();
    }

    /// Opens the problem's file (or selects its tab) with the cursor at the
    /// start of the diagnostic (US3.3).
    pub(crate) fn open_problem(
        &mut self,
        path: PathBuf,
        line: u32,
        column: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.nav_sync(cx);
        self.open_file(path.clone(), window, cx);
        let Some(state) = self
            .active_doc()
            .and_then(|id| self.editors.read(cx).doc(id))
            .filter(|d| d.path == path)
            .map(|d| d.state.clone())
        else {
            return;
        };
        let at = Position::new(line.saturating_sub(1), column.saturating_sub(1));
        state.update(cx, |state, cx| {
            state.set_cursor_position(at, window, cx);
            state.focus(window, cx);
        });
        // The code of a dependency, which a task named.
        let registry = &self.lsp.read(cx).registry;
        let inside = (self.workspace.projects.iter()).any(|p| path.starts_with(&p.root))
            || (registry.run_root_of(&path)).is_none_or(|root| path.starts_with(root));
        if !inside && let Some(id) = self.active_doc() {
            self.editors
                .update(cx, |editors, cx| editors.set_read_only(id, cx));
        }
        self.record_place(cx);
    }

    /// Whether row `ix` shows "Quick Fix…": always for a file that is not
    /// open, whose server cannot be asked, else once one has a fix (`075`
    /// US1.5).
    fn has_fix(&self, path: &Path, problem: &Diagnostic, cx: &App) -> bool {
        // Only a server knows fixes.
        if problem.server.is_none() {
            return false;
        }
        let registry = &self.lsp.read(cx).registry;
        if self.editors.read(cx).find(path).is_none() {
            return registry.offers(path).code_action;
        }
        let key = fix_key(registry, path, problem);
        let fixes = self.problems.as_ref().map(|p| &p.fixes);
        fixes.and_then(|f| f.get(&key)) == Some(&Some(true))
    }

    /// The selected row shows its way to a fix without a key or the mouse.
    pub(crate) fn ask_selected_fix(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = &self.problems {
            let pick = panel.pick;
            let pick = pick.unwrap_or_else(|| self.listed_problems(cx).first_problem());
            self.ask_row_fix(pick, cx);
        }
    }

    /// Asks once for the fixes of the row under the mouse or selected.
    fn ask_row_fix(&mut self, ix: usize, cx: &mut Context<Self>) {
        let row = self.listed_problems(cx).rows.into_iter().nth(ix);
        let Some(Row::Problem { path, problem }) = row else {
            return;
        };
        if problem.server.is_none() {
            return;
        }
        let registry = &self.lsp.read(cx).registry;
        let key = fix_key(registry, &path, &problem);
        let editors = self.editors.read(cx);
        let editable =
            (editors.find(&path).and_then(|id| editors.doc(id))).is_some_and(|doc| !doc.read_only);
        let Some(panel) = self.problems.as_mut().filter(|_| editable) else {
            return;
        };
        if panel.fixes.contains_key(&key) {
            return;
        }
        // Those of an earlier report are of no use.
        panel.fixes.retain(|k, _| k.0 != key.0 || k.1 == key.1);
        panel.fixes.insert(key.clone(), None);
        let asked = registry.code_actions(&path, problem.range, true);
        cx.spawn(async move |this, cx| {
            let fix = any_fix(asked).await;
            this.update(cx, |this, cx| {
                if let Some(panel) = &mut this.problems
                    && let Some(known) = panel.fixes.get_mut(&key)
                {
                    *known = Some(fix);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// "Send to agent" (US3.6): a mention of the line, then the message and
    /// its source, at the end of the composer of the session in the Chat
    /// tab, or of the New session draft. Several problems of a line share its
    /// mention (`078` R10). Nothing is sent.
    pub(crate) fn send_problems_to_agent(
        &mut self,
        path: PathBuf,
        problems: &[Diagnostic],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The line they are on: one may begin on a line above it.
        let Some(line) = problems.iter().map(|p| p.line).max() else {
            return;
        };
        let texts: Vec<String> = problems
            .iter()
            .map(|p| match &p.source {
                Some(source) => format!("{} ({source})", p.message),
                None => p.message.clone(),
            })
            .collect();
        let tail = format!(" {}", texts.join("; "));
        self.mention_in_chat(path, Some(line..=line), &tail, window, cx);
    }

    /// Puts a mention of `lines` of `path`, or of the whole file, and then
    /// `tail` at the end of the composer of the session in the Chat tab, or
    /// of the New session draft. Nothing is sent (FR-029, `084` FR-018).
    pub(crate) fn mention_in_chat(
        &mut self,
        path: PathBuf,
        lines: Option<std::ops::RangeInclusive<u32>>,
        tail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.agents.read(cx).selected_id().cloned() {
            self.select_session(&id, window, cx);
            self.append_file_mention(&id, path, lines, tail, window, cx);
            return;
        }
        // The draft has no mentions: the text names the file by its path in
        // the folder, where the agent can find it.
        let label = crate::mention_menu::file_label(&path, lines.as_ref());
        let folder = (self.workspace.projects.iter().map(|p| &p.root))
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.components().count())
            .cloned();
        let shown = (folder.as_ref())
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(&path);
        let label = shown.with_file_name(label).display().to_string();
        self.open_draft(folder, window, cx);
        let Some(task) = self.draft.as_ref().map(|d| d.read(cx).task.clone()) else {
            return;
        };
        task.update(cx, |task, cx| {
            let draft = task.value();
            let end = draft.len();
            let gap = if draft.is_empty() || draft.ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            task.set_selected_range(end..end, cx);
            task.insert(format!("{gap}@{label}{tail}"), window, cx);
            task.focus(window, cx);
        });
    }

    fn problems_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let listed = self.listed_problems(cx);
        let Some(panel) = self.problems.as_mut() else {
            return;
        };
        let last = listed.rows.len().saturating_sub(1);
        let pick = (panel.pick.unwrap_or_else(|| listed.first_problem())).min(last);
        let to = match (event.keystroke.key.as_str(), listed.rows.get(pick)) {
            ("down", _) => (pick + 1).min(last),
            ("up", _) => pick.saturating_sub(1),
            ("enter", Some(Row::Problem { path, problem })) => {
                let (path, line, column) = (path.clone(), problem.line, problem.column);
                cx.stop_propagation();
                self.open_problem(path, line, column, window, cx);
                return;
            }
            ("left", Some(Row::Problem { .. })) => (listed.rows[..pick].iter())
                .rposition(|row| matches!(row, Row::File { .. }))
                .unwrap_or(pick),
            (
                key,
                Some(Row::File {
                    path, collapsed, ..
                }),
            ) if key == "enter" || key == if *collapsed { "right" } else { "left" } => {
                self.toggle_problem_file(path.clone(), cx);
                pick
            }
            _ => return,
        };
        if let Some(panel) = &mut self.problems {
            panel.pick = Some(to);
        }
        self.problems_view
            .scroll
            .scroll_to_item(to, ScrollStrategy::Nearest);
        self.ask_row_fix(to, cx);
        cx.stop_propagation();
        cx.notify();
    }
}

/// `path` as seen from its folder; the whole of it outside.
fn inside<'a>(path: &'a Path, folder: Option<&Path>) -> &'a Path {
    folder
        .and_then(|f| path.strip_prefix(f).ok())
        .unwrap_or(path)
}

fn all_collapsed(rows: &[Row]) -> bool {
    rows.iter().all(|row| {
        matches!(
            row,
            Row::File {
                collapsed: true,
                ..
            }
        )
    })
}

fn fix_key(registry: &Registry, path: &Path, problem: &Diagnostic) -> FixKey {
    let generation = registry.diagnostics_generation(path);
    let range = &problem.range;
    (path.to_path_buf(), generation, range.start, range.end)
}

/// The panel, under the center column, while open.
pub(crate) fn render(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let panel = shell.problems.as_ref()?;
    let folder = shell.problems_folder(cx);
    let listed = shell.listed_problems(cx);
    let (shown, total) = (listed.shown, listed.total);
    let heading = if shown == total {
        format!("PROBLEMS \u{b7} {total}")
    } else {
        format!("PROBLEMS \u{b7} {shown} of {total}")
    };
    let maximized = shell.problems_view.maximized;
    let mut body = div()
        .id("problems-rows")
        .track_focus(&panel.focus)
        .on_key_down(cx.listener(Shell::problems_key))
        .role(Role::Tree)
        .aria_label("Problems")
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0();
    // A worktree has no switch of its own.
    let is_folder = |root: &PathBuf| shell.workspace.projects.iter().any(|p| p.root == *root);
    let mut off = None;
    let (tasks, more) = match &folder {
        Some(root) => {
            let registry = &shell.lsp.read(cx).registry;
            (registry.task_count(root) > 0, registry.has_more(root))
        }
        None => (false, false),
    };
    let clear = folder.clone().filter(|_| tasks);
    match folder.clone() {
        Some(root)
            if is_folder(&root)
                && (!shell.lsp_folder_on(&root, cx)
                    || !shell.state.is_trusted(&root).unwrap_or(false)) =>
        {
            let name = folder_name(shell, &root);
            let text = if total == 0 {
                format!("Language servers are off for {name}, so there are no diagnostics.")
            } else {
                format!("Language servers are off for {name}.")
            };
            off = Some(
                div()
                    .h(size(theme::PROBLEMS_OFF_HEIGHT))
                    .flex_shrink_0()
                    .px(size(theme::SPACE_16))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .child(
                        div()
                            .id("problems-off")
                            .text_color(color(theme::MUTED))
                            .aria_label(text.clone())
                            .child(text)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("problems-turn-on")
                            .h(size(theme::PROBLEMS_BUTTON_HEIGHT))
                            .px(size(theme::SPACE_12))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::BORDER_STRONG))
                            .bg(color(theme::ELEVATED))
                            .hover(|s| s.bg(color(theme::SELECTED)))
                            .cursor_pointer()
                            .text_size(size(theme::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(format!("Turn on for {name}"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_lsp_enabled(root.clone(), true, window, cx)
                            }))
                            .test_support(),
                    ),
            );
        }
        Some(root) if total == 0 => {
            let text = format!("No problems in {}.", folder_name(shell, &root));
            body = body.child(
                div()
                    .id("problems-none")
                    .h(size(theme::PROBLEMS_ROW_HEIGHT))
                    .px(size(theme::SPACE_16))
                    .flex()
                    .items_center()
                    .text_color(color(theme::MUTED))
                    .aria_label(text.clone())
                    .child(text)
                    .test_support(),
            );
        }
        _ => {}
    }
    if shown == 0 && total > 0 {
        let text = "No problems match the filter.";
        body =
            body.child(
                div()
                    .h(size(theme::PROBLEMS_ROW_HEIGHT))
                    .px(size(theme::SPACE_16))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .child(
                        div()
                            .id("problems-filtered-out")
                            .text_color(color(theme::MUTED))
                            .aria_label(text)
                            .child(text)
                            .test_support(),
                    )
                    .child(
                        chip()
                            .id("problems-clear-filter")
                            .role(Role::Button)
                            .aria_label("Clear Filters")
                            .cursor_pointer()
                            .hover(|s| s.bg(color(theme::SELECTED)))
                            .child("Clear Filters")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_problem_filter(window, cx)
                            }))
                            .test_support(),
                    ),
            );
    }
    let actions = actions(shell, &listed.rows, clear, cx);
    if !listed.rows.is_empty() {
        let pick = panel.pick.unwrap_or_else(|| listed.first_problem());
        let rows = listed.rows;
        body = body.child(
            uniform_list(
                "problems-list",
                rows.len(),
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    let is_problem = |row: &&Row| matches!(row, Row::Problem { .. });
                    let mut nth = rows[..range.start].iter().filter(is_problem).count();
                    let mut drawn = Vec::with_capacity(range.len());
                    for ix in range {
                        drawn.push(match &rows[ix] {
                            Row::File {
                                path,
                                count,
                                collapsed,
                            } => {
                                let rel = inside(path, folder.as_deref());
                                let file = (path.clone(), rel, *count, *collapsed);
                                file_row(ix, ix == pick, file, cx)
                            }
                            Row::Problem { path, problem } => {
                                let hovered = this.problems.as_ref().and_then(|p| p.hovered);
                                let near = ix == pick || Some(ix) == hovered;
                                let state = RowState {
                                    ix,
                                    nth,
                                    picked: ix == pick,
                                    near,
                                    fix: near && this.has_fix(path, problem, cx),
                                    flat: this.problems_view.flat,
                                };
                                nth += 1;
                                row(state, path.clone(), Diagnostic::clone(problem), cx)
                            }
                        });
                    }
                    drawn
                }),
            )
            .track_scroll(&shell.problems_view.scroll)
            .flex_1()
            .min_h_0(),
        );
    }
    Some(
        div()
            .id("problems")
            .relative()
            .map(|this| {
                if maximized {
                    this.flex_1()
                } else {
                    // The height may come from a taller window: it gives way
                    // to the center's least height.
                    this.h(size(shell.problems_height)).flex_shrink(1.)
                }
            })
            .min_h_0()
            .flex()
            .flex_col()
            .gap(gpui_kit::px(2.))
            .pt(size(theme::SPACE_6))
            .border_t_1()
            .border_color(color(theme::BORDER))
            .bg(color(theme::PANEL))
            .child(
                div()
                    .flex_shrink_0()
                    .h(size(theme::SEARCH_INPUT_HEIGHT))
                    .pl(size(theme::SPACE_16))
                    .pr(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .child(
                        div()
                            .id("problems-heading")
                            .flex_shrink_0()
                            .text_size(size(theme::TEXT_XS))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(theme::MUTED))
                            .aria_label(heading.clone())
                            .child(heading)
                            .test_support(),
                    )
                    .when(more, |this| this.child(first_shown()))
                    .child(div().flex_1())
                    .child(filter_field(shell, cx))
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap(size(theme::SPACE_2))
                            .children(actions),
                    ),
            )
            .child(body)
            .children(off)
            .when(!maximized, |this| {
                this.child(panels::handle(Side::Bottom, cx))
            })
            .children(panels::width_label(shell, Side::Bottom, cx))
            .test_support()
            .into_any_element(),
    )
}

/// Escape empties the field, Down goes to the list.
fn filter_field(shell: &Shell, cx: &mut Context<Shell>) -> impl gpui_kit::IntoElement {
    div()
        .id("problems-filter")
        .w(size(theme::PROBLEMS_FILTER_WIDTH))
        .min_w_0()
        .h(size(theme::SEARCH_INPUT_HEIGHT))
        .flex()
        .items_center()
        .pl(size(theme::SPACE_7))
        .rounded(size(theme::RADIUS_FIELD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::SUNKEN))
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
            let input = this.problems_view.input.clone();
            match event.keystroke.key.as_str() {
                "escape" if !input.read(cx).value().is_empty() => {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    this.problems_shown_anew(cx);
                }
                "escape" | "down" => {
                    if let Some(panel) = &this.problems {
                        window.focus(&panel.focus, cx);
                    }
                }
                _ => return,
            }
            cx.stop_propagation();
        }))
        .child(
            Input::new(&shell.problems_view.input)
                .appearance(false)
                .px_0()
                .text_size(size(theme::TEXT_SM)),
        )
        .test_support()
}

/// The buttons at the right of the heading, as in VS Code.
fn actions(
    shell: &Shell,
    rows: &[Row],
    clear: Option<PathBuf>,
    cx: &mut Context<Shell>,
) -> Vec<AnyElement> {
    let view = &shell.problems_view;
    let narrowed = view.kinds != Kinds::ALL || view.active_only;
    let filter = sidebar::action("problems-kinds", "More Filters\u{2026}", Codicon::Filter)
        .when(narrowed || view.menu.is_some(), |this| {
            this.bg(color(theme::SELECTED))
        })
        .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
            this.problems_view.menu = Some(event.position());
            cx.notify();
        }))
        .test_support();
    let (label, icon) = if !rows.is_empty() && all_collapsed(rows) {
        ("Expand All", Codicon::ExpandAll)
    } else {
        ("Collapse All", Codicon::CollapseAll)
    };
    let collapse = if view.flat || rows.is_empty() {
        let why = if view.flat { "a list" } else { "no problems" };
        sidebar::disabled_action("problems-collapse", label, icon, why)
    } else {
        sidebar::action("problems-collapse", label, icon)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_all_problem_files(cx)))
    };
    let (label, icon) = if view.flat {
        ("View as Tree", Codicon::ListTree)
    } else {
        ("View as List", Codicon::ListFlat)
    };
    let shape =
        sidebar::action("problems-shape", label, icon).on_click(cx.listener(|this, _, _, cx| {
            this.problems_view.flat = !this.problems_view.flat;
            this.problems_shown_anew(cx);
        }));
    let (label, icon) = if view.maximized {
        ("Restore Panel Size", Codicon::ScreenNormal)
    } else {
        ("Maximize Panel Size", Codicon::ScreenFull)
    };
    let maximize = sidebar::action("problems-maximize", label, icon)
        .on_click(cx.listener(|this, _, window, cx| this.toggle_problems_maximized(window, cx)));
    let close = sidebar::action("problems-close", "Close Panel", Codicon::Close)
        .on_click(cx.listener(|this, _, _, cx| this.toggle_problems(cx)));
    let line = div()
        .w(gpui_kit::px(1.))
        .h(size(theme::ICON_SIZE_SMALL))
        .mx(size(theme::SPACE_4))
        .bg(color(theme::BORDER_STRONG));
    let clear = clear.map(|root| clear_button(root, cx).into_any_element());
    [filter.into_any_element()]
        .into_iter()
        .chain(clear)
        .chain([
            collapse.test_support().into_any_element(),
            shape.test_support().into_any_element(),
            line.into_any_element(),
            maximize.test_support().into_any_element(),
            close.test_support().into_any_element(),
        ])
        .collect()
}

/// The menu of the filter button, over the window.
pub(crate) fn render_menu(shell: &Shell, cx: &mut Context<Shell>) -> Option<AnyElement> {
    let view = &shell.problems_view;
    let at = view.menu?;
    let items = [
        ("problems-show-errors", "Show Errors", view.kinds.errors),
        (
            "problems-show-warnings",
            "Show Warnings",
            view.kinds.warnings,
        ),
        ("problems-show-infos", "Show Infos", view.kinds.infos),
        (
            "problems-active-only",
            "Show Active File Only",
            view.active_only,
        ),
    ];
    let mut list = menu_list("problems-kinds-menu");
    for (n, (id, label, on)) in items.into_iter().enumerate() {
        list = list.child(
            menu_item(id.into(), label.into(), false)
                .gap(size(theme::SPACE_6))
                .role(Role::MenuItem)
                .aria_selected(on)
                .child(div().flex_1())
                .when(on, |this| {
                    this.child(codicon(Codicon::Check, 14., theme::FOREGROUND_BRIGHT))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let view = &mut this.problems_view;
                    let choice = match n {
                        0 => &mut view.kinds.errors,
                        1 => &mut view.kinds.warnings,
                        2 => &mut view.kinds.infos,
                        _ => &mut view.active_only,
                    };
                    *choice = !*choice;
                    this.problems_shown_anew(cx);
                }))
                .test_support(),
        );
    }
    Some(popup(
        "problems-kinds-menu",
        at,
        list,
        |this| this.problems_view.menu = None,
        cx,
    ))
}

/// A run reported more than is kept.
fn first_shown() -> impl gpui_kit::IntoElement {
    let text = "First 1,000 shown";
    div()
        .id("problems-more")
        .text_size(size(theme::TEXT_XS))
        .text_color(color(theme::MUTED))
        .aria_label(text)
        .child(text)
        .test_support()
}

fn clear_button(root: PathBuf, cx: &mut Context<Shell>) -> impl gpui_kit::IntoElement {
    sidebar::action("problems-clear", "Clear Task Problems", Codicon::ClearAll)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.lsp.update(cx, |lsp, cx| {
                lsp.registry.clear_reported(&root);
                cx.notify();
            });
        }))
        .test_support()
}

/// A file, where it is, and how many of its problems are listed.
fn file_row(
    ix: usize,
    picked: bool,
    (path, rel, count, collapsed): (PathBuf, &Path, usize, bool),
    cx: &mut Context<Shell>,
) -> AnyElement {
    let name = (rel.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let dir = rel.parent().map(key).unwrap_or_default();
    sidebar::tree_row(0)
        .id(format!("problems-file-{}", key(rel)))
        .pl(size(theme::SPACE_12))
        .cursor_pointer()
        .role(Role::TreeItem)
        .aria_label(format!("{name}, {count}"))
        .aria_expanded(!collapsed)
        .aria_selected(picked)
        .map(|row| {
            if picked {
                row.bg(color(theme::SELECTED))
            } else {
                row.hover(|s| s.bg(color(theme::ELEVATED)))
            }
        })
        .child(sidebar::twisty(Some(!collapsed)))
        .child(icons::material(icons::file_icon(&name)))
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(name),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(dir),
        )
        .child(sidebar::badge(search::group(count)))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            if let Some(panel) = this.problems.as_mut() {
                panel.pick = Some(ix);
                window.focus(&panel.focus, cx);
            }
            this.toggle_problem_file(path.clone(), cx)
        }))
        .test_support()
        .into_any_element()
}

struct RowState {
    ix: usize,
    /// Which problem of those in the rows.
    nth: usize,
    picked: bool,
    /// Selected or under the mouse.
    near: bool,
    fix: bool,
    flat: bool,
}

/// One problem: mark, message, "<source>(<code>) [Ln 1, Col 2]", after its
/// file's name in a list without files. Selected or under the mouse, also
/// "Quick Fix…" when there is one and "Send to agent".
fn row(state: RowState, path: PathBuf, d: Diagnostic, cx: &mut Context<Shell>) -> AnyElement {
    let (ix, nth) = (state.ix, state.nth);
    let (mark, tint) = match d.severity {
        Severity::Error => (Codicon::Error, theme::DANGER),
        Severity::Warning => (Codicon::Warning, theme::WARNING),
        Severity::Information | Severity::Hint => (Codicon::Info, theme::PRIMARY),
    };
    let mut place = match (&d.source, &d.code) {
        (Some(source), Some(code)) => format!("{source}({code}) "),
        (Some(text), None) | (None, Some(text)) => format!("{text} "),
        (None, None) => String::new(),
    };
    if state.flat
        && let Some(name) = path.file_name()
    {
        place = format!("{} {place}", name.to_string_lossy());
    }
    place = format!("{place}[Ln {}, Col {}]", d.line, d.column);
    let (line, column) = (d.line, d.column);
    let open_path = path.clone();
    sidebar::tree_row(0)
        .id(format!("problem-{nth}"))
        .pl(size(if state.flat {
            theme::SPACE_16
        } else {
            theme::REFERENCE_LINE_INSET
        }))
        .role(Role::TreeItem)
        .aria_selected(state.picked)
        .map(|row| {
            if state.picked {
                row.bg(color(theme::SELECTED))
            } else {
                row.hover(|s| s.bg(color(theme::ELEVATED)))
            }
        })
        .cursor_pointer()
        .on_hover(cx.listener(move |this, over: &bool, _, cx| {
            if let Some(panel) = this.problems.as_mut() {
                if *over {
                    panel.hovered = Some(ix);
                } else {
                    panel.hovered.take_if(|h| *h == ix);
                }
                cx.notify();
            }
            if *over {
                this.ask_row_fix(ix, cx);
            }
        }))
        .on_click(cx.listener(move |this, _, window, cx| {
            if let Some(panel) = this.problems.as_mut() {
                panel.pick = Some(ix);
            }
            this.open_problem(open_path.clone(), line, column, window, cx)
        }))
        .when(!state.flat, |r| {
            // Under the middle of the file's twisty.
            r.child(sidebar::guide(
                theme::SPACE_12 + theme::TREE_TWISTY_SIZE / 2.,
            ))
        })
        .child(codicon(mark, theme::ICON_SIZE_SMALL, tint))
        .child(
            div()
                .id(format!("problem-message-{nth}"))
                .min_w_0()
                .truncate()
                .text_color(color(theme::FOREGROUND))
                .aria_label(d.message.clone())
                // Servers add notes on lines of their own.
                .child(d.message.replace('\n', " "))
                .test_support(),
        )
        .child(
            div()
                .id(format!("problem-place-{nth}"))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .aria_label(place.clone())
                .child(place)
                .test_support(),
        )
        .child(div().flex_1())
        .when(state.fix, |r| {
            let path = path.clone();
            r.child(
                chip()
                    .id(format!("problem-fix-{nth}"))
                    .role(Role::Button)
                    .aria_label("Quick Fix\u{2026}")
                    .cursor_pointer()
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .child("Quick Fix\u{2026}")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.fix_problem(path.clone(), line, column, window, cx)
                    }))
                    .test_support(),
            )
        })
        .when(state.near, |r| {
            r.child(
                chip()
                    .id(format!("problem-send-{nth}"))
                    .role(Role::Button)
                    .aria_label("Send to agent")
                    .cursor_pointer()
                    .hover(|s| s.bg(color(theme::SELECTED)))
                    .child("Send to agent")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.send_problems_to_agent(
                            path.clone(),
                            std::slice::from_ref(&d),
                            window,
                            cx,
                        )
                    }))
                    .test_support(),
            )
        })
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use coris_lsp::Launcher;
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;
    use serde_json::{Value, json};

    use super::*;
    use crate::CenterTab;
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{act, open_lsp, settings_on, wait};
    use crate::task_problems::tests::listed;

    fn diagnostic(line: u32, start: u32, severity: u8, message: &str) -> Value {
        json!({
            "range": { "start": { "line": line, "character": start },
                       "end": { "line": line, "character": start + 2 } },
            "severity": severity, "message": message, "source": "fake"
        })
    }

    /// `c.txt` holds a warning, `d.txt` an error; both opened, `d.txt` last.
    fn script() -> Script {
        Script::default()
            .publish("c.txt", json!([diagnostic(1, 2, 2, "meh")]))
            .publish("d.txt", json!([diagnostic(0, 1, 1, "bad")]))
    }

    fn open(cx: &mut TestAppContext, o: &Opened, rel: &str) {
        let path = o.proj().join(rel);
        act(cx, o, |s, w, cx| s.open_file(path, w, cx));
    }

    fn open_both(cx: &mut TestAppContext, o: &Opened) {
        write(&o.proj(), "c.txt", "one\ntwo three\n");
        write(&o.proj(), "d.txt", "four\n");
        open(cx, o, "c.txt");
        open(cx, o, "d.txt");
        let shell = o.shell.clone();
        wait(cx, "both published", move |cx| {
            cx.update(|cx| shell.read(cx).lsp_problem_counts(cx)) == Some((1, 1))
        });
    }

    /// The active file's path and cursor.
    fn place(cx: &mut TestAppContext, o: &Opened) -> (String, Position) {
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap();
            let name = doc.path.file_name().unwrap().to_string_lossy().into_owned();
            (name, doc.state.read(cx).cursor_position())
        })
    }

    #[gpui_kit::test]
    fn the_counts_open_a_list_sorted_errors_first_that_opens_each_problem(cx: &mut TestAppContext) {
        let script = script();
        let o = open_lsp(cx, settings_on(), true, &script);
        open_both(cx, &o);
        assert!(!present(cx, o.window, "problems"));

        click(cx, o.window, "status-problems");
        assert_eq!(label(cx, o.window, "problems-heading"), "PROBLEMS \u{b7} 2");
        // The file with the error first.
        let top = |cx: &mut TestAppContext, id: &str| {
            with(cx, o.window, |w, _| w.find(id.to_owned()).bounds().origin.y)
        };
        let order = [
            "problems-file-d.txt",
            "problem-0",
            "problems-file-c.txt",
            "problem-1",
        ]
        .map(|id| top(cx, id));
        assert!(order.is_sorted(), "{order:?}");
        assert_eq!(label(cx, o.window, "problems-file-d.txt"), "d.txt, 1");
        assert_eq!(label(cx, o.window, "problem-message-0"), "bad");
        assert_eq!(label(cx, o.window, "problem-place-0"), "fake [Ln 1, Col 2]");
        assert_eq!(label(cx, o.window, "problem-message-1"), "meh");
        assert_eq!(label(cx, o.window, "problem-place-1"), "fake [Ln 2, Col 3]");

        click(cx, o.window, "problem-1");
        assert_eq!(place(cx, &o), ("c.txt".into(), Position::new(1, 2)));

        // Up over the file to the first problem, Enter opens it.
        focus_list(cx, &o);
        cx.simulate_keystrokes(o.window.into(), "up up enter");
        assert_eq!(place(cx, &o), ("d.txt".into(), Position::new(0, 1)));

        click(cx, o.window, "status-problems");
        assert!(!present(cx, o.window, "problems"), "the counts close it");
    }

    fn hover(cx: &mut TestAppContext, o: &Opened, id: &'static str) {
        let at = with(cx, o.window, |w, _| w.find(id).bounds().center());
        let mut mouse = gpui_kit::VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(at, None, gpui_kit::Modifiers::default());
        cx.run_until_parked();
    }

    fn focus_list(cx: &mut TestAppContext, o: &Opened) {
        let focus = cx.update(|cx| o.shell.read(cx).problems.as_ref().unwrap().focus.clone());
        with(cx, o.window, |window, cx| window.focus(&focus, cx));
    }

    /// The two problems of [`open_both`], with the panel open.
    fn open_panel(cx: &mut TestAppContext, script: &Script) -> Opened {
        let o = open_lsp(cx, settings_on(), true, script);
        open_both(cx, &o);
        act(cx, &o, |s, _, cx| s.show_problems(cx));
        o
    }

    /// US3.2 and 3.12.
    #[gpui_kit::test]
    fn files_collapse_one_by_one_and_together(cx: &mut TestAppContext) {
        let script = script();
        let o = open_panel(cx, &script);
        click(cx, o.window, "problems-file-d.txt");
        assert_eq!(listed(cx, &o), ["meh"]);
        let heading = label(cx, o.window, "problems-heading");
        assert_eq!(heading, "PROBLEMS \u{b7} 2", "none is filtered out");
        // The click selected the file.
        cx.simulate_keystrokes(o.window.into(), "right");
        assert_eq!(listed(cx, &o), ["bad", "meh"]);
        cx.simulate_keystrokes(o.window.into(), "down left left");
        assert_eq!(listed(cx, &o), ["meh"], "to its file, then closed");

        click(cx, o.window, "problems-collapse");
        assert!(listed(cx, &o).is_empty());
        assert_eq!(label(cx, o.window, "problems-collapse"), "Expand All");
        click(cx, o.window, "problems-collapse");
        assert_eq!(listed(cx, &o), ["bad", "meh"]);

        click(cx, o.window, "problems-shape");
        assert!(!present(cx, o.window, "problems-file-d.txt"));
        assert_eq!(
            label(cx, o.window, "problem-place-1"),
            "c.txt fake [Ln 2, Col 3]"
        );
        click(cx, o.window, "problems-shape");
        assert!(present(cx, o.window, "problems-file-d.txt"));
    }

    /// US3.10 and 3.11.
    #[gpui_kit::test]
    fn the_field_and_the_menu_filter_the_list(cx: &mut TestAppContext) {
        let script = script();
        let o = open_panel(cx, &script);
        click(cx, o.window, "problems-filter");
        with(cx, o.window, |window, cx| window.input("!d.*", cx));
        cx.run_until_parked();
        assert_eq!(listed(cx, &o), ["meh"]);
        assert_eq!(
            label(cx, o.window, "problems-heading"),
            "PROBLEMS \u{b7} 1 of 2"
        );
        assert_eq!(label(cx, o.window, "status-problems"), "1 error, 1 warning");
        // It is there again when the panel is.
        act(cx, &o, |s, _, cx| s.toggle_problems(cx));
        act(cx, &o, |s, _, cx| s.toggle_problems(cx));
        assert_eq!(listed(cx, &o), ["meh"]);
        click(cx, o.window, "problems-filter");
        cx.simulate_keystrokes(o.window.into(), "escape");
        assert_eq!(listed(cx, &o), ["bad", "meh"]);
        // Down leaves the field for the list.
        cx.simulate_keystrokes(o.window.into(), "down enter");
        assert_eq!(place(cx, &o), ("d.txt".into(), Position::new(0, 1)));

        click(cx, o.window, "problems-kinds");
        click(cx, o.window, "problems-show-errors");
        assert_eq!(listed(cx, &o), ["meh"]);
        click(cx, o.window, "problems-active-only");
        assert!(listed(cx, &o).is_empty(), "d.txt has only an error");
        click(cx, o.window, "problems-show-errors");
        assert_eq!(listed(cx, &o), ["bad"]);
        click(cx, o.window, "problems-show-errors");
        click(cx, o.window, "problems-kinds-menu-backdrop");
        assert!(!present(cx, o.window, "problems-kinds-menu"));
        assert!(present(cx, o.window, "problems-filtered-out"));
        click(cx, o.window, "problems-clear-filter");
        assert_eq!(listed(cx, &o), ["bad", "meh"]);
    }

    /// US3.13.
    #[gpui_kit::test]
    fn the_panel_takes_the_center_until_a_file_opens(cx: &mut TestAppContext) {
        let script = script();
        let o = open_panel(cx, &script);
        click(cx, o.window, "problems-maximize");
        assert!(!present(cx, o.window, "center"));
        assert!(!present(cx, o.window, "problems-resize"));
        assert_eq!(
            label(cx, o.window, "problems-maximize"),
            "Restore Panel Size"
        );
        // The file that was in front already.
        click(cx, o.window, "problem-0");
        assert!(present(cx, o.window, "center") && present(cx, o.window, "problems"));

        click(cx, o.window, "problems-maximize");
        click(cx, o.window, "problems-maximize");
        assert!(present(cx, o.window, "center"));
        click(cx, o.window, "problems-maximize");
        click(cx, o.window, "problems-close");
        assert!(present(cx, o.window, "center") && !present(cx, o.window, "problems"));
    }

    #[gpui_kit::test]
    fn an_off_folder_says_so_and_turns_on_from_the_panel(cx: &mut TestAppContext) {
        let mut settings = settings_on();
        settings["lsp"]["folders"][crate::lsp::tests::PROJ]["enabled"] = json!(false);
        let script = Script::default();
        let o = open_lsp(cx, settings, true, &script);
        open(cx, &o, "a.txt");
        assert!(!present(cx, o.window, "status-problems"), "servers are off");
        act(cx, &o, |s, _, cx| s.show_problems(cx));
        assert_eq!(
            label(cx, o.window, "problems-off"),
            "Language servers are off for proj, so there are no diagnostics."
        );
        assert_eq!(label(cx, o.window, "problems-heading"), "PROBLEMS \u{b7} 0");

        click(cx, o.window, "problems-turn-on");
        assert_eq!(crate::lsp::tests::written_switch(&o), Some(true));
        assert!(present(cx, o.window, "status-problems"));
        assert_eq!(label(cx, o.window, "problems-none"), "No problems in proj.");
    }

    #[gpui_kit::test]
    fn send_to_agent_without_a_session_fills_the_new_session_draft(cx: &mut TestAppContext) {
        let script = script();
        let o = open_lsp(cx, settings_on(), true, &script);
        open_both(cx, &o);
        act(cx, &o, |s, _, cx| s.show_problems(cx));
        assert!(!present(cx, o.window, "problem-send-1"), "not on every row");
        hover(cx, &o, "problem-1");
        click(cx, o.window, "problem-send-1");
        let (center, text) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let draft = shell.draft.as_ref().unwrap().read(cx);
            (shell.center, draft.task.read(cx).value().to_string())
        });
        assert_eq!(center, CenterTab::Chat);
        assert_eq!(text, "@c.txt:2 meh (fake)");
    }

    #[gpui_kit::test]
    fn a_burst_of_publishes_rebuilds_at_most_every_50_ms(cx: &mut TestAppContext) {
        let script = script();
        let o = open_lsp(cx, settings_on(), true, &script);
        open_both(cx, &o);
        let model = cx.update(|cx| o.shell.read(cx).lsp.clone());
        let notified = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = notified.clone();
        let _watch = cx.update(|cx| cx.observe(&model, move |_, _| seen.set(seen.get() + 1)));
        let state = cx.update(|cx| {
            let shell = o.shell.read(cx);
            shell
                .editors
                .read(cx)
                .doc(shell.active_doc().unwrap())
                .unwrap()
                .state
                .clone()
        });
        // Each edit makes the server publish again, handled as it comes.
        for _ in 0..10 {
            with(cx, o.window, |window, cx| {
                state.update(cx, |s, cx| s.insert("x", window, cx))
            });
            std::thread::sleep(std::time::Duration::from_millis(20));
            cx.run_until_parked();
        }
        assert!(
            notified.get() <= 1,
            "{} rebuilds without time passing",
            notified.get()
        );
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert!(notified.get() <= 2, "{} rebuilds in 50 ms", notified.get());
    }

    mod with_a_session {
        use coris_agent::testing::{Script as AgentScript, Step};
        use coris_agent::{Entry, MentionTarget, TokenKind};

        use super::*;
        use crate::agent_sessions::window_tests as agent;

        #[gpui_kit::test]
        fn send_to_agent_appends_a_line_mention_and_sends_nothing(cx: &mut TestAppContext) {
            let lsp = format!("\"lsp\": {}", settings_on()["lsp"]);
            let agent_script = AgentScript::new().on_prompt("*", vec![Step::say("", &["ok"])]);
            let o = agent::open_with(cx, agent_script, &lsp, |_| {});
            let given = script();
            act(cx, &o, move |shell, _, cx| {
                shell.set_lsp_launcher(Launcher::Fake(Arc::new(move |_| given.clone())), cx)
            });
            let id = agent::start(cx, &o, "");
            agent::wait_idle(cx, &o, &id);
            let agents = agent::agents(cx, &o);
            let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
            with(cx, o.window, |window, cx| {
                composer.update(cx, |c, cx| c.set_value("look", window, cx))
            });
            open_both(cx, &o);
            act(cx, &o, |s, _, cx| s.show_problems(cx));
            click(cx, o.window, "problem-send-0");

            assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Chat);
            let text = cx.update(|cx| composer.read(cx).value().to_string());
            assert_eq!(text, "look @d.txt:1 bad (fake)");
            let kinds: Vec<TokenKind> = cx.update(|cx| {
                agents
                    .read(cx)
                    .session(&id)
                    .unwrap()
                    .token_kinds
                    .values()
                    .cloned()
                    .collect()
            });
            assert!(matches!(
                &kinds[..],
                [TokenKind::Mention(m)] if matches!(&m.target, MentionTarget::Range { lines, .. } if *lines == (1..=1))
            ));
            let sent = agent::entries(cx, &o, &id)
                .into_iter()
                .filter(|e| matches!(e, Entry::User { .. }))
                .count();
            assert_eq!(sent, 0, "nothing is sent");
        }
    }
}
