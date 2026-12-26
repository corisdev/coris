//! The Tests view of the right sidebar (`specs/077-test-explorer` US2,
//! `Tests.dc.html` cards 3 to 5): the counts of the last run, what went wrong
//! with it, and the tree of folder › package › file › module › test.
//!
//! Which rows there are is decided in `coris_project::testing::rows`;
//! `testing.rs` runs what is pressed here.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use coris_project::testing::{
    Choice, Counts, Filter, Look, Pick, RowKind, RunEnd, State, TestId, TestRow, Tool, rows,
};
use gpui_kit::base::POPUP_PRIORITY;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, DismissEvent, Div, Entity, FocusHandle,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Point, Role, ScrollStrategy, SharedString,
    Stateful, StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window, anchored, deferred, div, point, px, uniform_list,
};

use crate::icons::{Codicon, codicon};
use crate::tasks_panel::{folder_name, icon_button};
use crate::test_marks::{state_icon, state_text, time_text};
use crate::theme::{self, color, size};
use crate::widgets::chip;
use crate::{Shell, sidebar};

const ROW: &str = "test-row";
/// A level of the tree, and what a test has in the place of a twisty.
const INDENT: f32 = 16.;
const LEAF: f32 = 14.;
/// The space kept between the menu and the window's edges.
const EDGE: Pixels = px(8.);

/// How the view shows the tests of one window.
pub(crate) struct View {
    /// The filter field, while it is shown.
    filter: Option<(Entity<InputState>, Subscription)>,
    /// Only the tests that failed.
    failed_only: bool,
    collapsed: HashSet<Pick>,
    /// The row that Enter runs.
    selected: Option<Pick>,
    pub(crate) focus: FocusHandle,
    menu: Option<OpenMenu>,
    scroll: UniformListScrollHandle,
    /// The rows as they were drawn last, and what they were made from.
    listed: RefCell<Option<(u64, Filter, Rc<Listed>)>>,
}

struct OpenMenu {
    at: Point<Pixels>,
    popup: Entity<PopupMenu>,
    _closed: Subscription,
}

/// The rows of all folders.
#[derive(Default)]
struct Listed {
    rows: Vec<TestRow>,
    tests: usize,
    failed: usize,
    /// What failed in the runs that are counted.
    of_shown: Vec<(PathBuf, Vec<TestId>)>,
}

impl View {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            filter: None,
            failed_only: false,
            collapsed: HashSet::new(),
            selected: None,
            focus: cx.focus_handle(),
            menu: None,
            scroll: UniformListScrollHandle::new(),
            listed: RefCell::new(None),
        }
    }

    pub(crate) fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    fn wanted(&self, cx: &App) -> Filter {
        let text = self
            .filter
            .as_ref()
            .map(|(input, _)| input.read(cx).value());
        Filter {
            text: text.map(|t| t.to_string()).unwrap_or_default(),
            failed: self.failed_only,
        }
    }
}

impl Shell {
    /// The rows as the filter leaves them; made again only when something
    /// changed.
    fn listed_tests(&self, cx: &App) -> Rc<Listed> {
        let tests = &self.tests;
        let filter = tests.view.wanted(cx);
        let mut kept = tests.view.listed.borrow_mut();
        if let Some((version, of, listed)) = &*kept
            && (*version, of) == (tests.version, &filter)
        {
            return listed.clone();
        }
        let mut all = Listed {
            of_shown: tests.failed_of_shown(),
            ..Listed::default()
        };
        for root in &tests.roots {
            let label = folder_name(self, root);
            let Some(folder) = tests.folder(root) else {
                all.rows.push(folder_row(root, label));
                continue;
            };
            let of = rows(
                folder,
                &label,
                &tests.results,
                &tests.view.collapsed,
                &filter,
            );
            all.rows.extend(of.rows);
            all.tests += of.tests;
            all.failed += of.failed;
        }
        let listed = Rc::new(all);
        *kept = Some((tests.version, filter, listed.clone()));
        listed
    }

    fn toggle_test_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.tests.view;
        if view.filter.take().is_some() {
            view.failed_only = false;
            view.focus.focus(window, cx);
        } else {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter tests"));
            let changed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            input.update(cx, |input, cx| input.focus(window, cx));
            view.filter = Some((input, changed));
        }
        cx.notify();
    }

    /// "Show" under a turn: the view, with only the tests that failed when
    /// some did (`082` US1.3).
    pub(crate) fn show_tests_of_run(
        &mut self,
        failed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_right(crate::RightTab::Tests, cx);
        // Its field says why only some are there.
        if failed && self.tests.view.filter.is_none() {
            self.toggle_test_filter(window, cx);
        }
        self.tests.view.failed_only = failed;
        cx.notify();
    }

    fn fold_test_row(&mut self, pick: &Pick, collapsed: bool, cx: &mut Context<Self>) {
        let view = &mut self.tests.view;
        match collapsed {
            true => view.collapsed.insert(pick.clone()),
            false => view.collapsed.remove(pick),
        };
        self.tests.version += 1;
        cx.notify();
    }

    fn collapse_all_tests(&mut self, cx: &mut Context<Self>) {
        let roots = self.tests.roots.iter();
        let folders: Vec<Pick> = roots.map(|r| Pick::Folder(r.as_path().into())).collect();
        self.tests.view.collapsed.extend(folders);
        self.tests.version += 1;
        cx.notify();
    }

    /// A click on a row: a test opens, what holds tests opens or closes.
    fn click_test_row(&mut self, row: &TestRow, window: &mut Window, cx: &mut Context<Self>) {
        let view = &mut self.tests.view;
        view.selected = Some(row.pick.clone());
        view.focus.focus(window, cx);
        if row.expandable {
            self.fold_test_row(&row.pick, !row.collapsed, cx);
        } else if let Pick::Item(id) = &row.pick {
            self.go_to_test(id, window, cx);
        }
        cx.notify();
    }

    /// Up and Down move, Left and Right close and open, Enter runs, and
    /// Shift F10 or the menu key opens the menu of the row.
    fn test_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let listed = self.listed_tests(cx);
        let rows = &listed.rows;
        let selected = self.tests.view.selected.as_ref();
        let at = selected.and_then(|pick| rows.iter().position(|row| row.pick == *pick));
        let key = event.keystroke.key.as_str();
        let next = match (key, at) {
            ("enter", Some(at)) => {
                return self.run_tests(vec![rows[at].pick.clone()], window, cx);
            }
            ("menu" | "f10", Some(at)) if key == "menu" || event.keystroke.modifiers.shift => {
                let list = self.tests.view.scroll.0.borrow().base_handle.clone();
                let row = theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE);
                let left = px(4. + INDENT * (rows[at].depth + 1) as f32);
                let below =
                    list.bounds().origin + list.offset() + point(left, row * (at + 1) as f32);
                return self.open_test_menu(vec![rows[at].pick.clone()], below, window, cx);
            }
            ("left", Some(at)) if rows[at].expandable && !rows[at].collapsed => {
                return self.fold_test_row(&rows[at].pick, true, cx);
            }
            ("left", Some(at)) => {
                let above = rows[..at]
                    .iter()
                    .rposition(|row| row.depth < rows[at].depth);
                above.unwrap_or(at)
            }
            ("right", Some(at)) if rows[at].collapsed => {
                return self.fold_test_row(&rows[at].pick, false, cx);
            }
            ("down", Some(at)) => at + 1,
            ("right", Some(at)) if rows[at].expandable => at + 1,
            ("up", Some(at)) => at.saturating_sub(1),
            ("down" | "up", None) => 0,
            _ => return,
        };
        if let Some(row) = rows.get(next) {
            self.tests.view.selected = Some(row.pick.clone());
            (self.tests.view.scroll).scroll_to_item(next, ScrollStrategy::Nearest);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The menu of a mark or a row: what can be done with `picks`, which are
    /// of one folder.
    pub(crate) fn open_test_menu(
        &mut self,
        picks: Vec<Pick>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = picks.first().map(|pick| pick.root().to_path_buf()) else {
            return;
        };
        let one = matches!(&picks[..], [Pick::Item(id)] if {
            let folder = self.tests.folder(&root);
            folder.and_then(|f| f.find(id)).is_some_and(|item| item.is_test())
        });
        let terminal = picks.iter().find_map(|pick| match pick {
            Pick::Item(id) => self.test_terminal(id),
            _ => None,
        });
        let failed = self.tests.failed_in(&picks);
        let sends = self.send_target(&root, cx).is_ok();
        let shell = cx.entity().downgrade();
        // Each item does its part with what was picked.
        type Act = Rc<dyn Fn(&mut Shell, &mut Window, &mut Context<Shell>)>;
        let item = move |label: &'static str, on: bool, act: Act| {
            let shell = shell.clone();
            PopupMenuItem::new(label)
                .disabled(!on)
                .on_click(move |_, window, cx| {
                    shell.update(cx, |this, cx| act(this, window, cx)).ok();
                })
        };
        // The choice is that of a folder; its worktrees follow it.
        let folder = matches!(&picks[..], [Pick::Folder(_)] if self.task_owner(&root) == root);
        let after = folder.then(|| (root.clone(), self.tests_after_turn(&root)));
        let after = after.into_iter().flat_map(|(root, now)| {
            Choice::ALL.map(|choice| {
                let root = root.clone();
                let choose: Act = Rc::new(move |this, window, cx| {
                    this.choose_tests_after_turn(&root, choice, window, cx)
                });
                item(choice.label(), true, choose).checked(choice == now)
            })
        });
        let after: Vec<PopupMenuItem> = after.collect();
        let (run, copy) = (picks.clone(), picks);
        // The keys go back to where they were: the tree, or the text.
        let before = window.focused(cx);
        let popup = PopupMenu::build(window, cx, |menu, _, _| {
            menu.min_w(size(280.))
                .when_some(before, |menu, before| menu.action_context(before))
                .item(item(
                    if one { "Run Test" } else { "Run Tests" },
                    true,
                    Rc::new(move |this, window, cx| this.run_tests(run.clone(), window, cx)),
                ))
                .item(item(
                    "Show Output",
                    terminal.is_some(),
                    Rc::new(move |this, window, cx| {
                        if let Some(terminal) = terminal {
                            this.show_test_terminal(terminal, window, cx);
                        }
                    }),
                ))
                .when(!failed.is_empty(), |menu| {
                    let act = move |this: &mut Shell, window: &mut Window, cx: &mut Context<_>| {
                        this.send_tests_to_agent(&root, failed.clone(), window, cx)
                    };
                    menu.item(item("Send to agent", sends, Rc::new(act)))
                })
                .separator()
                .item(item(
                    "Copy Command",
                    true,
                    Rc::new(move |this, _, cx| this.copy_test_command(&copy, cx)),
                ))
                .when(!after.is_empty(), |menu| {
                    let menu = menu.separator().label("Run After Each Turn");
                    after.into_iter().fold(menu, PopupMenu::item)
                })
        });
        let closed = cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
            this.tests.view.menu = None;
            cx.notify();
        });
        popup.focus_handle(cx).focus(window, cx);
        self.tests.view.menu = Some(OpenMenu {
            at,
            popup,
            _closed: closed,
        });
        cx.notify();
    }
}

/// The menu of a mark or a row, over the window.
pub(crate) fn render_menu(shell: &Shell) -> Option<AnyElement> {
    let menu = shell.tests.view.menu.as_ref()?;
    let popup = anchored()
        .position(menu.at)
        .snap_to_window_with_margin(EDGE)
        .child(menu.popup.clone());
    let layer = deferred(div().absolute().child(popup)).with_priority(POPUP_PRIORITY);
    Some(layer.into_any_element())
}

/// The row of a folder that is not read yet.
fn folder_row(root: &Path, label: String) -> TestRow {
    TestRow {
        pick: Pick::Folder(root.into()),
        kind: RowKind::Folder,
        depth: 0,
        label,
        detail: "",
        look: Look {
            state: State::NotRun,
            out_of_date: false,
        },
        time: None,
        expandable: false,
        collapsed: false,
        skipped_in_code: false,
        place: None,
    }
}

fn small(text: impl Into<SharedString>) -> Div {
    div()
        .flex_shrink_0()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text.into())
}

/// Words that act when pressed, as in the cards of the design.
fn link(id: impl Into<SharedString>, label: &'static str, token: u32) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_shrink_0()
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(token))
        .hover(|style| style.text_color(color(theme::FOREGROUND_BRIGHT)))
        .child(label)
}

/// A link that is off, and why.
fn off(link: Stateful<Div>, why: impl Into<SharedString>) -> Stateful<Div> {
    let why: SharedString = why.into();
    link.text_color(color(theme::SUBTLE))
        .cursor_default()
        .aria_description(why.clone())
        .tooltip(move |window, cx| Tooltip::new(why.clone()).build(window, cx))
}

/// The row under the title: what the last run gave, or how many tests there
/// are.
fn counts_row(shell: &Shell, listed: &Listed, cx: &mut Context<Shell>) -> Div {
    let runs: Vec<_> = shell.tests.shown().collect();
    let mut sum = Counts::default();
    let mut took = Duration::ZERO;
    for run in &runs {
        sum.passed += run.counts.passed;
        sum.failed += run.counts.failed;
        sum.skipped += run.counts.skipped;
        took = took.max(run.took.unwrap_or_else(|| run.started.elapsed()));
    }
    let mut parts: Vec<(String, u32)> = Vec::new();
    for (count, state, token) in [
        (sum.passed, State::Passed, theme::SUCCESS),
        (sum.failed, State::Failed, theme::DANGER),
        (sum.skipped, State::Skipped, theme::MUTED),
    ] {
        if count > 0 {
            parts.push((format!("{count} {}", state.label()), token));
        }
    }
    let goes_on = runs.iter().any(|run| run.end.is_none());
    if runs.is_empty() {
        let s = if listed.tests == 1 { "" } else { "s" };
        parts.push((format!("{} test{s}", listed.tests), theme::MUTED));
    } else {
        if parts.is_empty() {
            let text = if goes_on { "Running" } else { "No test ran" };
            parts.push((text.into(), theme::MUTED));
        }
        if runs.iter().any(|run| run.end == Some(RunEnd::Stopped)) {
            parts.push(("stopped".into(), theme::MUTED));
        }
        let time = match goes_on {
            true => format!("{}s", took.as_secs()),
            false => time_text(took),
        };
        parts.push((time, theme::MUTED));
    }
    let label: Vec<&str> = parts.iter().map(|(text, _)| text.as_str()).collect();
    let label = label.join(" \u{b7} ");
    let mut words = div()
        .id("tests-counts")
        .role(Role::Status)
        .aria_label(label)
        .min_w_0()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4));
    for (n, (text, token)) in parts.into_iter().enumerate() {
        words = words
            .when(n > 0, |this| this.child("\u{b7}"))
            .child(div().text_color(color(token)).child(text));
    }

    let failed = listed.of_shown.clone();
    let send = (!failed.is_empty()).then(|| {
        let send = link("tests-send", "Send failures", theme::AGENT);
        let targets = failed.iter().map(|(root, _)| shell.send_target(root, cx));
        match targets.collect::<Result<Vec<_>, _>>() {
            Err(why) => off(send, why).test_support(),
            Ok(_) => send
                .tooltip(|window, cx| Tooltip::new("Send failures to agent").build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    for (root, ids) in failed.clone() {
                        this.send_tests_to_agent(&root, ids, window, cx);
                    }
                }))
                .test_support(),
        }
    });
    div()
        .h(size(24.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .px(size(theme::SPACE_12))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .whitespace_nowrap()
        .child(words.test_support())
        .child(div().flex_1())
        .children(send)
}

/// What the runs that are counted cannot tell by the tree: that nothing was
/// built, or that some results are missing (FR-008).
fn cards(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    let several = shell.tests.roots.len() > 1;
    let mut cards = Vec::new();
    for run in shell.tests.shown() {
        let (id, n) = (run.id, run.id.0);
        let output = shell.test_run_terminal(id).map(|terminal| {
            link(format!("tests-output-{n}"), "Show Output", theme::PRIMARY)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.show_test_terminal(terminal, window, cx)
                }))
                .test_support()
                .into_any_element()
        });
        let (icon, token, title, mut detail, links) = match run.end {
            Some(RunEnd::DidNotBuild) => {
                let errors = shell.build_errors(id, cx).len();
                let mut said = Vec::new();
                match errors {
                    0 => {}
                    1 => said.push("1 error".to_owned()),
                    n => said.push(format!("{n} errors")),
                }
                said.push(match run.counts == Counts::default() {
                    true => "no test ran".to_owned(),
                    false => "not all tests ran".to_owned(),
                });
                let root: PathBuf = run.root.to_path_buf();
                let show = (errors > 0).then(|| {
                    let label = "Show Problems";
                    link(format!("tests-problems-{n}"), label, theme::PRIMARY)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.show_run_problems(root.clone(), cx)
                        }))
                        .test_support()
                        .into_any_element()
                });
                let send = link(format!("tests-send-{n}"), "Send to agent", theme::AGENT);
                let send = match shell.send_target(&run.root, cx) {
                    Err(why) => off(send, why),
                    Ok(_) => send.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.send_build_to_agent(id, window, cx)
                    })),
                };
                let send = send.test_support().into_any_element();
                let links: Vec<AnyElement> = show.or(output).into_iter().chain([send]).collect();
                let detail = said.join(" \u{b7} ");
                // Vitest and Jest build nothing.
                let title = match run.commands.iter().any(|c| c.tool == Tool::Cargo) {
                    true => "Did not build",
                    false => "Did not start",
                };
                (Codicon::Error, theme::DANGER, title, detail, links)
            }
            Some(RunEnd::Incomplete { reported, read }) => {
                let tool = run.commands.first().map(|c| c.tool);
                let same = run.commands.iter().all(|c| Some(c.tool) == tool);
                let tool = match tool.filter(|_| same) {
                    Some(Tool::Cargo) => "cargo reports",
                    Some(tool) => &format!("{} reports", tool.label()),
                    None => "The tools report",
                };
                (
                    Codicon::Warning,
                    theme::WARNING,
                    "Results may be incomplete",
                    format!("{tool} {reported} tests, {read} were read"),
                    output.into_iter().collect(),
                )
            }
            _ => continue,
        };
        if several {
            let place = folder_name(shell, &run.root);
            detail = match detail.is_empty() {
                true => place,
                false => format!("{place} \u{b7} {detail}"),
            };
        }
        cards.push(
            div()
                .id(SharedString::from(format!("tests-card-{n}")))
                .role(Role::Status)
                .aria_label(format!("{title}: {detail}"))
                .flex_shrink_0()
                .mx(size(theme::SPACE_10))
                .mb(size(theme::SPACE_6))
                .px(size(theme::SPACE_12))
                .py(size(9.))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(theme::BORDER_STRONG))
                .bg(color(theme::ELEVATED))
                .text_size(theme::text(theme::TEXT_BASE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(size(theme::SPACE_8))
                        .child(codicon(icon, 15., token))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(title),
                        ),
                )
                .child(small(detail).flex_shrink_1().whitespace_normal())
                .child(div().flex().gap(size(theme::SPACE_16)).children(links))
                .test_support()
                .into_any_element(),
        );
    }
    cards
}

/// Run or Stop, Go to Test and Send to agent, over the end of a row that is
/// selected or under the mouse.
fn row_actions(
    shell: &Shell,
    ix: usize,
    row: &TestRow,
    selected: bool,
    cx: &mut Context<Shell>,
) -> Div {
    let root = row.pick.root().to_path_buf();
    let pick = row.pick.clone();
    let what = if row.kind == RowKind::Test {
        "Test"
    } else {
        "Tests"
    };
    let first = if row.look.state == State::Running && shell.tests.results.is_running(&root) {
        let id = format!("test-stop-{ix}");
        icon_button(
            id,
            "Stop",
            "Stop",
            Codicon::DebugStop,
            11.,
            theme::DANGER,
            true,
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.stop_tests(&root, cx);
        }))
    } else {
        let label = if what == "Test" {
            "Run Test"
        } else {
            "Run Tests"
        };
        let on = !row.skipped_in_code;
        let tip = match on {
            true => format!("{label} (Enter)"),
            false => "Skipped in the code: remove that to run it".into(),
        };
        let id = format!("test-run-{ix}");
        icon_button(id, label, tip, Codicon::Play, 14., theme::MUTED, on).when(on, |this| {
            this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.run_tests(vec![pick.clone()], window, cx);
            }))
        })
    };
    let go = match &row.pick {
        Pick::Item(id) if row.place.is_some() || row.look.state == State::Failed => {
            let id = id.clone();
            let label = match row.kind {
                RowKind::Test => "Go to Test",
                _ => "Go to File",
            };
            let name = format!("test-go-{ix}");
            let button = icon_button(
                name,
                label,
                label,
                Codicon::GoToFile,
                14.,
                theme::MUTED,
                true,
            );
            Some(
                button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.go_to_test(&id, window, cx);
                })),
            )
        }
        _ => None,
    };
    let send = (row.look.state == State::Failed && !row.expandable).then(|| {
        let target = shell.send_target(row.pick.root(), cx);
        let on = target.is_ok();
        let tip = target.err().unwrap_or_else(|| "Send to agent".into());
        let id = format!("test-send-{ix}");
        let pick = row.pick.clone();
        icon_button(
            id,
            "Send to agent",
            tip,
            Codicon::Send,
            14.,
            theme::AGENT,
            on,
        )
        .when(on, |this| {
            this.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let failed = this.tests.failed_in(std::slice::from_ref(&pick));
                this.send_tests_to_agent(pick.root(), failed, window, cx);
            }))
        })
    });
    let bg = if selected {
        theme::SELECTED
    } else {
        theme::ELEVATED
    };
    div()
        .absolute()
        .top_0()
        .right(size(theme::SPACE_4))
        .h_full()
        .flex()
        .items_center()
        .bg(color(bg))
        .when(!selected, |this| {
            this.opacity(0.).group_hover(ROW, |style| style.opacity(1.))
        })
        .child(first.test_support())
        .children(go.map(|go| go.test_support()))
        .children(send.map(|send| send.test_support()))
}

fn row(shell: &Shell, ix: usize, row: &TestRow, cx: &mut Context<Shell>) -> AnyElement {
    let folder = (row.kind == RowKind::Folder).then(|| row.pick.root());
    let listed = folder.map(|root| shell.tests.folder(root));
    let detail = match listed {
        Some(None) => "Reading files\u{2026}",
        Some(Some(folder)) if folder.is_empty() => "No tests found",
        _ => row.detail,
    };
    let tip = match listed.flatten().map_or(0, |folder| folder.unread) {
        0 => None,
        1 => Some(SharedString::from("1 file could not be read")),
        n => Some(format!("{n} files could not be read").into()),
    };
    // Only a run says so of a Vitest test that is not skipped in the code.
    let end = match row.look.state {
        State::Skipped if !row.expandable => {
            let cargo = !matches!(&row.pick, Pick::Item(id)
                if matches!(id.target, coris_project::testing::TargetKind::File(_)));
            Some(if cargo { "ignored" } else { "skipped" }.to_owned())
        }
        State::Running => None,
        _ => row.time.map(time_text),
    };
    let state = state_text(row.look.state, row.look.out_of_date);
    let label = [
        &row.label,
        detail,
        &state,
        end.as_deref().unwrap_or_default(),
    ];
    let label: Vec<&str> = label.into_iter().filter(|part| !part.is_empty()).collect();
    let selected = shell.tests.view.selected.as_ref() == Some(&row.pick);
    let twisty = row.expandable.then_some(!row.collapsed);
    let inset = 4. + INDENT * row.depth as f32;
    let inset = if row.kind == RowKind::Folder || row.expandable {
        inset
    } else {
        inset + LEAF
    };
    let after = folder.map(|root| shell.tests_after_turn(root));
    let after = after.filter(|choice| *choice != Choice::Off).map(|choice| {
        let words = format!("Tests run after each turn: {}", choice.label());
        let tip = words.clone();
        div()
            .id(SharedString::from(format!("tests-after-{ix}")))
            .role(Role::Image)
            .aria_label(words)
            .flex_shrink_0()
            .child(codicon(Codicon::Eye, 14., theme::AGENT))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .test_support()
    });
    let worktree = folder.is_some_and(|root| shell.tasks.worktrees.contains_key(&**root));
    let (clicked, picked) = (row.clone(), row.pick.clone());
    let mut line = div()
        .id(SharedString::from(format!("test-row-{ix}")))
        .group(ROW)
        .relative()
        .w_full()
        .h(theme::room(theme::TREE_ROW_HEIGHT, theme::TEXT_BASE))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_5))
        .pl(size(inset))
        .pr(size(theme::SPACE_10))
        .text_size(theme::text(theme::TEXT_BASE))
        .whitespace_nowrap()
        .cursor_pointer()
        .role(Role::TreeItem)
        .aria_label(label.join(" "))
        .aria_selected(selected)
        .when_some(twisty, |this, open| this.aria_expanded(open))
        .map(|this| match selected {
            true => this.bg(color(theme::SELECTED)),
            false => this.hover(|style| style.bg(color(theme::ELEVATED))),
        });
    for level in 0..row.depth {
        line = line.child(sidebar::guide(12. + INDENT * level as f32));
    }
    line.when(row.expandable || row.kind == RowKind::Folder, |this| {
        this.child(sidebar::twisty(twisty))
    })
    .child(state_icon(row.look.state, row.look.out_of_date, 14.))
    .when(worktree, |this| {
        let glyph = theme::ICON_SIZE_SMALL;
        this.child(codicon(Codicon::Worktree, glyph, theme::MUTED))
    })
    .child(
        div()
            .min_w_0()
            .truncate()
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .when(folder.is_some(), |this| {
                this.font_weight(FontWeight::SEMIBOLD)
            })
            .child(row.label.clone()),
    )
    .when(!detail.is_empty(), |this| this.child(small(detail)))
    .child(div().flex_1())
    .children(end.map(small))
    .children(after)
    .child(row_actions(shell, ix, row, selected, cx))
    .when_some(tip, |this, tip| {
        this.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
    })
    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.click_test_row(&clicked, window, cx)
    }))
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.tests.view.selected = Some(picked.clone());
            this.open_test_menu(vec![picked.clone()], event.position, window, cx);
        }),
    )
    .test_support()
    .into_any_element()
}

/// The field, and which tests show.
fn filter_part(shell: &Shell, listed: &Listed, cx: &mut Context<Shell>) -> Option<Div> {
    let (input, _) = shell.tests.view.filter.as_ref()?;
    let only = shell.tests.view.failed_only;
    let choice = |id: &'static str, text: String, failed: bool| {
        chip()
            .id(id)
            .role(Role::RadioButton)
            .aria_label(text.clone())
            .aria_selected(only == failed)
            .cursor_pointer()
            .when(only == failed, |this| {
                this.bg(color(theme::PRIMARY_TINT))
                    .border_color(color(theme::PRIMARY))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
            })
            .child(text)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.tests.view.failed_only = failed;
                cx.notify();
            }))
            .test_support()
    };
    let chips = div()
        .flex()
        .gap(size(theme::SPACE_6))
        .child(choice(
            "tests-only-failed",
            format!("Failed \u{b7} {}", listed.failed),
            true,
        ))
        .child(choice(
            "tests-show-all",
            format!("All \u{b7} {}", listed.tests),
            false,
        ));
    Some(
        div()
            .flex_shrink_0()
            .px(size(theme::SPACE_10))
            .pb(size(theme::SPACE_6))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.toggle_test_filter(window, cx);
                }
            }))
            .child(
                div()
                    .id("tests-filter-field")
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
            .child(chips),
    )
}

fn note(id: &'static str, text: &'static str) -> impl IntoElement {
    small(text)
        .id(id)
        .px(size(theme::SPACE_12))
        .pb(size(theme::SPACE_6))
        .whitespace_normal()
        .aria_label(text)
        .test_support()
}

/// The view: title row, counts, filter, what went wrong, and the tree.
pub fn render(shell: &Shell, cx: &mut Context<Shell>) -> AnyElement {
    let listed = shell.listed_tests(cx);
    let filtering = shell.tests.view.filter.is_some();
    let glyph = match filtering {
        true => theme::FOREGROUND_BRIGHT,
        false => theme::MUTED,
    };
    let (any, failed) = (listed.tests > 0, listed.failed > 0);
    type Act = fn(&mut Shell, &mut Window, &mut Context<Shell>);
    let button = |id: &str, label: &'static str, icon, token, on: bool, act: Act| {
        icon_button(id.into(), label, label, icon, 15., token, on)
            .when(on, |this| {
                this.on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| act(this, window, cx)),
                )
            })
            .test_support()
            .into_any_element()
    };
    let muted = theme::MUTED;
    let actions = vec![
        button(
            "tests-run-all",
            "Run All Tests",
            Codicon::RunAll,
            muted,
            any,
            |this, w, cx| this.run_all_tests(w, cx),
        ),
        button(
            "tests-run-failed",
            "Run Failed Tests",
            Codicon::RunErrors,
            muted,
            failed,
            |this, w, cx| this.run_failed_tests(w, cx),
        ),
        button(
            "tests-filter",
            "Filter",
            Codicon::Filter,
            glyph,
            true,
            |this, w, cx| this.toggle_test_filter(w, cx),
        ),
        button(
            "tests-refresh",
            "Refresh",
            Codicon::Refresh,
            muted,
            true,
            |this, _, cx| this.refresh_tests(cx),
        ),
        button(
            "tests-collapse",
            "Collapse All",
            Codicon::CollapseAll,
            muted,
            true,
            |this, _, cx| this.collapse_all_tests(cx),
        ),
    ];
    let not_followed = (!shell.tests.not_watched.is_empty()).then(|| {
        let text = "Changes on disk are not followed. Press Refresh to read the files again.";
        note("tests-not-followed", text)
    });
    let nothing = listed.rows.is_empty().then(|| {
        let text = match filtering {
            true => "No tests match the filter.",
            false => "No folder is open.",
        };
        note("tests-none", text)
    });
    let filter = filter_part(shell, &listed, cx);
    let count = listed.rows.len();
    let list = uniform_list(
        "tests-list",
        count,
        cx.processor(|this, range: Range<usize>, _, cx| {
            let listed = this.listed_tests(cx);
            let range = range.start..range.end.min(listed.rows.len());
            range
                .map(|ix| row(this, ix, &listed.rows[ix], cx))
                .collect::<Vec<_>>()
        }),
    )
    .track_scroll(&shell.tests.view.scroll)
    .size_full();
    div()
        .id("tests-view")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .child(sidebar::title_row("Tests", actions))
        .child(counts_row(shell, &listed, cx))
        .children(filter)
        .children(not_followed)
        .children(cards(shell, cx))
        .children(nothing)
        .child(
            div()
                .id("tests-tree")
                .track_focus(&shell.tests.view.focus)
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.test_key(event, window, cx)
                }))
                .flex_1()
                .min_h_0()
                .role(Role::Tree)
                .aria_label("Tests")
                .child(list)
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use coris_project::testing::TargetKind;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

    use super::*;
    use crate::edit_commands::tests::{act, place, press, type_in};
    use crate::files::tests::{Opened, open_proj, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::tasks_panel::tests::{project_with_worktree, states, trust, wait_until};
    use crate::testing::tests::{
        FAILS, IGNORED, PASSES, api, asked, cargo, lib, open_view, orders, pick, program, state,
        use_cargo, wait_tests,
    };

    /// The rows of the tree, top to bottom, as a screen reader has them.
    fn listed(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let mut rows = Vec::new();
        while present(cx, o.window, &format!("test-row-{}", rows.len())) {
            rows.push(label(cx, o.window, &format!("test-row-{}", rows.len())));
        }
        rows
    }

    /// The row of what `label` begins with.
    fn row_of(cx: &mut TestAppContext, o: &Opened, name: &str) -> usize {
        let rows = listed(cx, o);
        let at = rows.iter().position(|row| row.starts_with(name));
        at.unwrap_or_else(|| panic!("{name} in {rows:?}"))
    }

    fn press_on(cx: &mut TestAppContext, o: &Opened, what: &str, name: &str) {
        let at = row_of(cx, o, name);
        click(cx, o.window, &format!("{what}-{at}"));
    }

    fn is_on(cx: &mut TestAppContext, o: &Opened, id: &str) -> bool {
        let id = id.to_owned();
        with(cx, o.window, move |w, _| w.find(id).description().is_none())
    }

    /// US2.1, US2.2, SC-004: read from files, after Tasks in the icon bar.
    #[gpui_kit::test]
    fn the_view_lists_every_test_and_starts_nothing(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let (tasks, tests, timeline) = with(cx, o.window, |w, _| {
            let x = |id: &'static str| w.find(id).bounds().origin.x;
            (
                x("right-tab-Tasks"),
                x("right-tab-Tests"),
                x("right-tab-Timeline"),
            )
        });
        assert!(tasks < tests && tests < timeline);
        assert_eq!(
            listed(cx, &o),
            [
                "proj Rust not run",
                "api cargo test not run",
                "src/lib.rs not run",
                "orders not run",
                "refunds_in_full not run",
                "rejects_too_much not run",
                "refunds_twice skipped ignored",
                "lives not run",
                "tests/more.rs not run",
                "extra not run",
                "lives not run",
            ]
        );
        assert_eq!(label(cx, o.window, "tests-counts"), "6 tests");
        assert!(!is_on(cx, &o, "tests-run-failed"));
        assert!(asked(&o).is_empty() && states(cx, &o).is_empty());
        assert_eq!(cx.update(|cx| o.shell.read(cx).terminals.tabs.len()), 0);
        // The view is restored with the workspace's layout.
        let key = cx.update(|cx| o.shell.read(cx).workspace.key().unwrap());
        let saved = cx.update(|cx| o.shell.read(cx).state.load_layout(&key).unwrap().unwrap());
        assert_eq!(saved.right_tab, coris_workspace::LayoutTab::Tests);
    }

    #[gpui_kit::test]
    fn a_folder_without_tests_says_so(cx: &mut TestAppContext) {
        let o = open_view(cx, |proj| write(proj, "notes.txt", ""));
        assert_eq!(listed(cx, &o), ["proj No tests found not run"]);
        assert!(!is_on(cx, &o, "tests-run-all"));
    }

    /// US2.3, US2.4: rows and counts change while a run goes on.
    #[gpui_kit::test]
    fn a_group_runs_and_its_rows_change_as_tests_end(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let (first, rest) = {
            let all = orders();
            let at = all.find(&format!("test {FAILS}")).unwrap();
            (all[..at].to_owned(), all[at..].to_owned())
        };
        let bin = o.dir.path().join("bin");
        write(&bin, "rest", &rest);
        let bin = bin.display();
        let more =
            format!("while [ ! -e '{bin}/go' ]; do sleep 0.02; done; cat '{bin}/rest'; exit 101");
        cargo(&o, &first, &more);
        press_on(cx, &o, "test-run", "orders");
        let (window, shell) = (o.window, o.shell.clone());
        let passed = lib(&o, PASSES);
        wait_until(cx, "the first result", move |cx| {
            cx.update(|cx| {
                let results = &shell.read(cx).tests.results;
                results
                    .of(&passed)
                    .is_some_and(|r| r.state == State::Passed)
            })
        });
        let counts = label(cx, window, "tests-counts");
        assert!(
            counts.starts_with("1 passed \u{b7} 1 skipped \u{b7} "),
            "{counts}"
        );
        let rows = listed(cx, &o);
        assert_eq!(rows[0], "proj Rust running");
        assert_eq!(rows[3], "orders running");
        assert_eq!(rows[4], "refunds_in_full passed");
        assert_eq!(rows[5], "rejects_too_much running");
        assert_eq!(rows[7], "lives not run", "nobody asked for it");
        assert!(present(cx, o.window, "test-stop-5"));

        write(o.dir.path(), "bin/go", "");
        wait_tests(cx, &o);
        assert_eq!(
            asked(&o),
            ["test -p api --lib --no-fail-fast -- orders::tests::"]
        );
        let counts = label(cx, window, "tests-counts");
        let sums = "1 passed \u{b7} 1 failed \u{b7} 1 skipped \u{b7} ";
        assert!(counts.starts_with(sums), "{counts}");
        let rows = listed(cx, &o);
        assert_eq!(rows[0], "proj Rust failed");
        assert_eq!(rows[2], "src/lib.rs failed 0.03s");
        assert_eq!(rows[5], "rejects_too_much failed");
        assert!(!present(cx, o.window, "test-stop-5"));
    }

    /// US2.7: from a row that runs.
    #[gpui_kit::test]
    fn stop_puts_the_rows_back(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        cargo(&o, "", "sleep 30");
        press_on(cx, &o, "test-run", "rejects_too_much");
        press_on(cx, &o, "test-stop", "rejects_too_much");
        assert_eq!(wait_tests(cx, &o), RunEnd::Stopped);
        assert_eq!(listed(cx, &o)[5], "rejects_too_much not run");
        let counts = label(cx, o.window, "tests-counts");
        assert!(counts.starts_with("No test ran \u{b7} stopped"), "{counts}");
    }

    /// US2.3, US2.5: the filter, and Run Failed.
    #[gpui_kit::test]
    fn the_filter_shows_failed_tests_and_those_of_a_name(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        click(cx, o.window, "tests-run-all");
        let shell = o.shell.clone();
        wait_until(cx, "the run", move |cx| {
            cx.update(|cx| shell.read(cx).tests.shown().count() == 1)
        });
        wait_tests(cx, &o);
        click(cx, o.window, "tests-filter");
        assert_eq!(label(cx, o.window, "tests-only-failed"), "Failed \u{b7} 1");
        assert_eq!(label(cx, o.window, "tests-show-all"), "All \u{b7} 6");
        click(cx, o.window, "tests-only-failed");
        assert_eq!(
            listed(cx, &o),
            [
                "proj Rust failed",
                "api cargo test failed",
                "src/lib.rs failed 0.03s",
                "orders failed",
                "rejects_too_much failed",
            ]
        );
        click(cx, o.window, "tests-show-all");
        act(cx, &o, |s, w, cx| {
            let (input, _) = s.tests.view.filter.as_ref().unwrap();
            input.clone().update(cx, |input, cx| input.focus(w, cx));
        });
        type_in(cx, &o, "extra");
        assert_eq!(
            listed(cx, &o)[2..],
            ["tests/more.rs not run", "extra not run"]
        );
        type_in(cx, &o, "none");
        assert!(listed(cx, &o).is_empty() && present(cx, o.window, "tests-none"));
        press(cx, &o, "escape");
        assert_eq!(listed(cx, &o).len(), 11);

        click(cx, o.window, "tests-run-failed");
        wait_tests(cx, &o);
        let failed = format!("test -p api --lib --no-fail-fast -- --exact {FAILS}");
        assert_eq!(asked(&o)[1..], [failed]);
    }

    /// US2.6: the test, or the line that failed.
    #[gpui_kit::test]
    fn a_click_opens_the_test_or_the_line_that_failed(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        press_on(cx, &o, "test-row", "refunds_in_full");
        assert_eq!(place(cx, &o), (6, 1));
        pick(cx, &o, &[lib(&o, "orders::tests")]);
        wait_tests(cx, &o);
        press_on(cx, &o, "test-row", "rejects_too_much");
        assert_eq!(place(cx, &o), (13, 1));
        press_on(cx, &o, "test-go", "src/lib.rs");
        assert_eq!(place(cx, &o), (1, 1));
    }

    /// FR-012: every action of a row without the mouse.
    #[gpui_kit::test]
    fn the_tree_works_by_keyboard(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        act(cx, &o, |s, w, cx| s.tests.view.focus.focus(w, cx));
        let selected = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, _| {
                let rows = w.find_all_by_role(Role::TreeItem);
                let row = rows.iter().find(|row| row.selected() == Some(true));
                row.and_then(|row| row.label())
                    .unwrap_or_default()
                    .to_string()
            })
        };
        for key in ["down", "down", "down", "down"] {
            press(cx, &o, key);
        }
        assert_eq!(selected(cx), "orders not run");
        press(cx, &o, "left");
        assert_eq!(listed(cx, &o).len(), 8, "closed");
        press(cx, &o, "right");
        press(cx, &o, "right");
        assert_eq!(selected(cx), "refunds_in_full not run");
        press(cx, &o, "left");
        press(cx, &o, "left");
        press(cx, &o, "left");
        assert_eq!(selected(cx), "src/lib.rs not run");
        press(cx, &o, "right");
        press(cx, &o, "right");
        press(cx, &o, "right");
        press(cx, &o, "down");
        press(cx, &o, "enter");
        wait_tests(cx, &o);
        assert!(asked(&o)[0].ends_with(FAILS), "{:?}", asked(&o));

        // The menu has the actions of the mark.
        act(cx, &o, |s, w, cx| s.tests.view.focus.focus(w, cx));
        press(cx, &o, "shift-f10");
        let items = with(cx, o.window, |w, _| {
            w.find_all_by_role(Role::MenuItem).len()
        });
        assert_eq!(items, 4);
        press(cx, &o, "escape");
        press(cx, &o, "down");
        assert_eq!(selected(cx), "refunds_twice skipped ignored");
        press(cx, &o, "enter");
        wait_tests(cx, &o);
        assert!(asked(&o)[1].ends_with(IGNORED), "{:?}", asked(&o));
    }

    #[gpui_kit::test]
    fn collapse_all_leaves_the_folders(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        click(cx, o.window, "tests-collapse");
        assert_eq!(listed(cx, &o), ["proj Rust not run"]);
        click(cx, o.window, "test-row-0");
        assert_eq!(listed(cx, &o).len(), 11);
        // Its menu has no test to send.
        right_click(cx, o.window, "test-row-0");
        let items = with(cx, o.window, |w, _| {
            w.find_all_by_role(Role::MenuItem).len()
        });
        // Three, and the title and choices of what runs after each turn.
        assert_eq!(items, 3 + 4);
    }

    /// FR-004, FR-003: a row goes with its file; Refresh reads again.
    #[gpui_kit::test]
    fn a_row_goes_with_its_file(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        let extra = program("tests/more.rs", &[("extra", "ok"), ("made_later", "ok")]);
        cargo(&o, &extra, "");
        press_on(cx, &o, "test-run", "tests/more.rs");
        wait_tests(cx, &o);
        // Only the run told of this one.
        assert!(listed(cx, &o).contains(&"made_later passed".to_owned()));
        std::fs::remove_file(o.proj().join("tests/more.rs")).unwrap();
        click(cx, o.window, "tests-refresh");
        let rows = listed(cx, &o);
        assert_eq!(rows.len(), 8, "{rows:?}");
        let gone = coris_project::testing::TestId {
            path: vec!["extra".into()],
            ..crate::testing::tests::id(&o, TargetKind::Test("more".into()), "extra")
        };
        assert_eq!(state(cx, &o, &gone), State::NotRun);
    }

    /// A worktree follows its folder and runs in its own directory.
    #[gpui_kit::test]
    fn a_worktree_follows_its_folder_and_runs_in_place(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            api(proj);
            project_with_worktree(proj);
            write(proj, "src/lib.rs", "pub mod orders;\n");
        });
        cargo(&o, &orders(), "pwd >> \"$0.log\"; exit 101");
        use_cargo(cx, &o);
        trust(cx, &o);
        let shell = o.shell.clone();
        wait_until(cx, "the worktree", move |cx| {
            cx.update(|cx| shell.read(cx).tests.roots.len() == 2)
        });
        click(cx, o.window, "right-tab-Tests");
        cx.run_until_parked();
        let rows = listed(cx, &o);
        let tree = row_of(cx, &o, "proj-fix");
        assert!(rows[0].starts_with("proj Rust") && tree > 0);
        click(cx, o.window, &format!("test-run-{tree}"));
        wait_until(cx, "cargo", |_| asked(&o).len() == 2);
        let dir = std::fs::canonicalize(o.dir.path().join("proj-fix")).unwrap();
        assert_eq!(asked(&o)[1], dir.display().to_string());
        let shell = o.shell.clone();
        wait_until(cx, "the end", move |cx| {
            cx.update(|cx| shell.read(cx).tests.shown().all(|run| run.end.is_some()))
        });
        // The folder's own tests have no result of it.
        assert_eq!(state(cx, &o, &lib(&o, FAILS)), State::NotRun);
        assert!(label(cx, o.window, "test-row-0").ends_with("not run"));
    }

    /// FR-013: results are not saved.
    #[gpui_kit::test]
    fn a_window_that_opens_again_has_no_result(cx: &mut TestAppContext) {
        let o = open_view(cx, api);
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        act(cx, &o, |s, _, cx| s.save_layout(cx));
        let workspace = coris_workspace::Workspace::single(o.proj());
        let (window, shell) =
            crate::tests::open_second(cx, &o.shell, workspace, &o.dir.path().join("user"));
        cx.run_until_parked();
        // The saved layout shows the view, and its tests are read.
        assert_eq!(label(cx, window, "tests-counts"), "6 tests");
        let result = cx.update(|cx| {
            let of = &shell.read(cx).tests.results;
            of.of(&lib(&o, FAILS)).is_some()
        });
        assert!(!result);
    }
}
