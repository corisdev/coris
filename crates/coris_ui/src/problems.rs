//! The PROBLEMS panel under the editor (`019` User Story 3): every problem
//! of the active file's folder, errors first.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use coris_lsp::Registry;
use coris_lsp::diagnostics::{Diagnostic, Severity};
use gpui_kit::component::input::Position;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, InteractiveElement as _, IntoElement as _, KeyDownEvent,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, div,
};

use crate::Shell;
use crate::code_actions::any_fix;
use crate::editor::DocId;
use crate::tasks_panel::folder_name;
use crate::theme::{self, color, size};
use crate::widgets::chip;

/// The panel's state while open.
pub(crate) struct Problems {
    pub(crate) focus: gpui_kit::FocusHandle,
    /// The highlighted row, for Up, Down and Enter.
    pub(crate) pick: usize,
    /// The row under the mouse.
    hovered: Option<usize>,
    /// Whether the rows asked about have a fix; `None` until a server says.
    fixes: BTreeMap<FixKey, Option<bool>>,
    /// Where a run was whose number was clicked, and the file that was
    /// active then (`076`).
    pub(crate) of_run: Option<(PathBuf, Option<DocId>)>,
}

/// A problem in an open file: its place, and the file's diagnostics it is of.
type FixKey = (PathBuf, u64, usize, usize);

impl Shell {
    /// The status bar counts open or close the panel (US3.1).
    pub(crate) fn toggle_problems(&mut self, cx: &mut Context<Self>) {
        self.problems = match self.problems.take() {
            Some(_) => None,
            None => Some(Problems {
                focus: cx.focus_handle(),
                pick: 0,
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
            panel.pick = 0;
            panel.of_run = Some((root, doc));
        }
        cx.notify();
    }

    fn problem_rows(&self, cx: &App) -> Vec<(PathBuf, Diagnostic)> {
        self.problems_folder(cx)
            .map(|f| self.lsp.read(cx).registry.problems(&f))
            .unwrap_or_default()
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
        if let Some(pick) = self.problems.as_ref().map(|p| p.pick) {
            self.ask_row_fix(pick, cx);
        }
    }

    /// Asks once for the fixes of the row under the mouse or selected.
    fn ask_row_fix(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some((path, problem)) = self.problem_rows(cx).into_iter().nth(ix) else {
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
    /// tab, or of the New session draft. Nothing is sent.
    pub(crate) fn send_problem_to_agent(
        &mut self,
        path: PathBuf,
        problem: &Diagnostic,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tail = match &problem.source {
            Some(source) => format!(" {} ({source})", problem.message),
            None => format!(" {}", problem.message),
        };
        let lines = problem.line..=problem.line;
        self.mention_in_chat(path, Some(lines), &tail, window, cx);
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
        let rows = self.problem_rows(cx);
        let Some(panel) = self.problems.as_mut() else {
            return;
        };
        match event.keystroke.key.as_str() {
            "down" => panel.pick = (panel.pick + 1).min(rows.len().saturating_sub(1)),
            "up" => panel.pick = panel.pick.saturating_sub(1),
            "enter" => {
                if let Some((path, d)) = rows.get(panel.pick) {
                    let (path, line, column) = (path.clone(), d.line, d.column);
                    self.open_problem(path, line, column, window, cx);
                }
                return;
            }
            _ => return,
        }
        let pick = panel.pick;
        self.ask_row_fix(pick, cx);
        cx.stop_propagation();
        cx.notify();
    }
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
    let rows = shell.problem_rows(cx);
    let active = shell
        .active_doc()
        .and_then(|id| shell.editors.read(cx).doc(id).map(|d| d.path.clone()));
    let heading = format!("PROBLEMS \u{b7} {}", rows.len());
    let mut body = div()
        .id("problems-rows")
        .flex()
        .flex_col()
        .max_h(size(theme::PROBLEMS_MAX_HEIGHT))
        .overflow_y_scroll();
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
    match folder {
        Some(root)
            if is_folder(&root)
                && (!shell.lsp_folder_on(&root, cx)
                    || !shell.state.is_trusted(&root).unwrap_or(false)) =>
        {
            let name = folder_name(shell, &root);
            let text = if rows.is_empty() {
                format!("Language servers are off for {name}, so there are no diagnostics.")
            } else {
                format!("Language servers are off for {name}.")
            };
            off = Some(
                div()
                    .h(size(theme::PROBLEMS_OFF_HEIGHT))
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
        Some(root) if rows.is_empty() => {
            let text = format!("No problems in {}.", folder_name(shell, &root));
            body = body.child(
                div()
                    .id("problems-none")
                    .h(size(theme::PROBLEMS_ROW_HEIGHT))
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
    for (ix, (path, d)) in rows.into_iter().enumerate() {
        let near = ix == panel.pick || Some(ix) == panel.hovered;
        let fix = near && shell.has_fix(&path, &d, cx);
        let picked = ix == panel.pick;
        body = body.child(row(ix, (picked, fix), path, d, active.as_deref(), cx));
    }
    Some(
        div()
            .id("problems")
            .track_focus(&panel.focus)
            .on_key_down(cx.listener(Shell::problems_key))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(gpui_kit::px(2.))
            .py(size(theme::SPACE_8))
            .px(size(theme::SPACE_16))
            .border_t_1()
            .border_color(color(theme::BORDER))
            .bg(color(theme::PANEL))
            .child(
                div()
                    .id("problems-heading")
                    .h(size(theme::PROBLEMS_HEADING_HEIGHT))
                    .flex()
                    .items_center()
                    .text_size(size(theme::TEXT_XS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::MUTED))
                    .aria_label(heading.clone())
                    .child(heading)
                    .test_support()
                    .map(|heading| {
                        div()
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_12))
                            .child(heading)
                            .when(more, |this| this.child(first_shown()))
                            .child(div().flex_1())
                            .children(clear.map(|root| clear_button(root, cx)))
                    }),
            )
            .child(body)
            .children(off)
            .test_support()
            .into_any_element(),
    )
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
    chip()
        .id("problems-clear")
        .role(Role::Button)
        .aria_label("Clear Task Problems")
        .cursor_pointer()
        .hover(|s| s.bg(color(theme::SELECTED)))
        .child("Clear Task Problems")
        .on_click(cx.listener(move |this, _, _, cx| {
            this.lsp.update(cx, |lsp, cx| {
                lsp.registry.clear_reported(&root);
                cx.notify();
            });
        }))
        .test_support()
}

/// One problem: mark, message, "<file> <line>:<column> · <source>" (the
/// file left out for the active one), "Quick Fix…" when `fix` says so, and
/// "Send to agent".
fn row(
    ix: usize,
    (picked, fix): (bool, bool),
    path: PathBuf,
    d: Diagnostic,
    active: Option<&Path>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let (mark, tint) = match d.severity {
        Severity::Error => ("\u{25cf}", theme::DANGER),
        Severity::Warning => ("\u{25b2}", theme::WARNING),
        Severity::Information | Severity::Hint => ("\u{25cf}", theme::PRIMARY),
    };
    let mut place = format!("{}:{}", d.line, d.column);
    if active != Some(path.as_path()) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        place = format!("{name} {place}");
    }
    if let Some(source) = &d.source {
        place = format!("{place} \u{b7} {source}");
    }
    let (line, column) = (d.line, d.column);
    let open_path = path.clone();
    div()
        .id(format!("problem-{ix}"))
        .h(size(theme::PROBLEMS_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .pr(size(theme::SPACE_10))
        .text_size(size(theme::TEXT_BASE))
        .whitespace_nowrap()
        .when(picked, |r| r.bg(color(theme::SELECTED)))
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
                panel.pick = ix;
            }
            this.open_problem(open_path.clone(), line, column, window, cx)
        }))
        .child(div().text_color(color(tint)).child(mark))
        .child(
            div()
                .id(format!("problem-message-{ix}"))
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_color(color(theme::FOREGROUND))
                .aria_label(d.message.clone())
                .child(d.message.clone())
                .test_support(),
        )
        .child(
            div()
                .id(format!("problem-place-{ix}"))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .aria_label(place.clone())
                .child(place)
                .test_support(),
        )
        .child(div().flex_1())
        .when(fix, |r| {
            let path = path.clone();
            r.child(
                chip()
                    .id(format!("problem-fix-{ix}"))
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
        .child(
            chip()
                .id(format!("problem-send-{ix}"))
                .cursor_pointer()
                .hover(|s| s.bg(color(theme::SELECTED)))
                .child("Send to agent")
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.send_problem_to_agent(path.clone(), &d, window, cx)
                }))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use coris_lsp::Launcher;
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    use super::*;
    use crate::CenterTab;
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{act, open_lsp, settings_on, wait};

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
        // The error first; the active file's name is left out.
        assert_eq!(label(cx, o.window, "problem-message-0"), "bad");
        assert_eq!(label(cx, o.window, "problem-place-0"), "1:2 \u{b7} fake");
        assert_eq!(label(cx, o.window, "problem-message-1"), "meh");
        assert_eq!(
            label(cx, o.window, "problem-place-1"),
            "c.txt 2:3 \u{b7} fake"
        );

        click(cx, o.window, "problem-1");
        assert_eq!(place(cx, &o), ("c.txt".into(), Position::new(1, 2)));
        // Now c.txt is active: its name goes, d.txt's shows.
        assert_eq!(
            label(cx, o.window, "problem-place-0"),
            "d.txt 1:2 \u{b7} fake"
        );

        // Up to the first row, Enter opens it.
        let focus = cx.update(|cx| o.shell.read(cx).problems.as_ref().unwrap().focus.clone());
        with(cx, o.window, |window, cx| window.focus(&focus, cx));
        cx.simulate_keystrokes(o.window.into(), "up enter");
        assert_eq!(place(cx, &o), ("d.txt".into(), Position::new(0, 1)));

        click(cx, o.window, "status-problems");
        assert!(!present(cx, o.window, "problems"), "the counts close it");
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
