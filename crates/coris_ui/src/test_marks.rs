//! Tests in the editor (`specs/077-test-explorer` US1, `Tests.dc.html` cards
//! 1 and 2): a mark beside the line of each test and group, why one failed
//! at the end of the line that did, and the card over both.
//!
//! The marks stand in the strip that the editor keeps for the bar of agent
//! lines, made wider (research R10). The editor has no hook for a button
//! there, so they are elements of a canvas, placed row by row where the
//! editor just laid its rows out.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coris_git::age_ago;
use coris_project::tasks::duration_text;
use coris_project::testing::{
    Failure, FolderTests, Item, Pick, State, TargetKind, TestId, TestResult, at_line,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, ClickEvent, ContentMask, Context,
    ElementId, FontWeight, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Render, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, TestSupportExt as _, WeakEntity, Window, canvas, div, fill, point, px,
};

use crate::Shell;
use crate::blame_view::after_line;
use crate::editor::{DocId, FileView};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, spinning};

/// The text is parsed again this long after an edit.
pub(crate) const EDIT_REST: Duration = Duration::from_millis(100);
/// Between the end of a line and why it failed, and the least room for that.
const FAILURE_GAP: f32 = 20.;
const FAILURE_LEAST: f32 = 40.;

/// The tests of the open files.
#[derive(Default)]
pub(crate) struct Marks {
    /// As the text of the tab has them, saved or not.
    items: HashMap<DocId, Arc<Vec<(TestId, Item)>>>,
    tasks: HashMap<DocId, Task<()>>,
    drawn: RefCell<HashMap<DocId, Drawn>>,
}

/// What a file draws, and what that was made from.
struct Drawn {
    version: u64,
    modified: bool,
    items: Arc<Vec<(TestId, Item)>>,
    marks: Arc<DocMarks>,
}

#[derive(Default)]
pub(crate) struct DocMarks {
    marks: Vec<Mark>,
    failures: Vec<FailedLine>,
}

/// The mark of a line.
#[derive(Clone)]
struct Mark {
    row: usize,
    /// More than one when the file is in several targets.
    ids: Vec<TestId>,
    name: SharedString,
    state: State,
    out_of_date: bool,
    /// Only a change of the code makes it run.
    skipped_in_code: bool,
}

/// Why a test failed, at the line that did.
#[derive(Clone)]
struct FailedLine {
    row: usize,
    id: TestId,
    text: SharedString,
    out_of_date: bool,
}

/// What the file view needs to draw them.
#[derive(Clone)]
pub struct Column {
    marks: Arc<DocMarks>,
    agent_bars: Vec<Range<usize>>,
    /// The menu of a mark is open: no card comes over it.
    menu: bool,
}

/// "0.04s", "2.5s", "1m 12s".
pub(crate) fn time_text(time: Duration) -> String {
    let secs = time.as_secs_f64();
    match secs {
        ..0.095 => format!("{secs:.2}s"),
        ..9.95 => format!("{secs:.1}s"),
        _ => duration_text(time.as_secs()),
    }
}

/// How a state looks: the shape says it as well as the colour, which goes
/// when it is out of date.
pub(crate) fn state_icon(state: State, out_of_date: bool, px_size: f32) -> AnyElement {
    let (icon, token) = match state {
        State::Running => {
            // As large as the design's ring, in the place of the others.
            let ring = px_size - 4.;
            return div()
                .size(px(px_size))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .child(spinning(
                    codicon(Codicon::Loading, ring, theme::PRIMARY),
                    "test-spinner",
                ))
                .into_any_element();
        }
        State::NotRun => (Codicon::Play, theme::MUTED),
        State::Passed => (Codicon::Pass, theme::SUCCESS),
        State::Failed => (Codicon::Error, theme::DANGER),
        State::Skipped => (Codicon::CircleSlash, theme::MUTED),
    };
    let token = if out_of_date { theme::SUBTLE } else { token };
    codicon(icon, px_size, token).into_any_element()
}

/// "failed", "passed, out of date".
pub(crate) fn state_text(state: State, out_of_date: bool) -> String {
    let more = if out_of_date { ", out of date" } else { "" };
    format!("{}{more}", state.label())
}

/// Whether Vitest or Jest skips it whoever asks.
fn skipped_in_code(id: &TestId, item: &Item) -> bool {
    matches!(id.target, TargetKind::File(_)) && item.skipped
}

/// What the tab `path` shows of `items`, which its text has.
fn draw(
    folder: &FolderTests,
    results: &coris_project::testing::Results,
    path: &Path,
    items: &[(TestId, Item)],
    modified: bool,
) -> DocMarks {
    let mut lines: BTreeMap<u32, Vec<&(TestId, Item)>> = BTreeMap::new();
    for item in items {
        lines.entry(item.1.line.max(1)).or_default().push(item);
    }
    let marks = lines.into_iter().filter_map(|(line, items)| {
        let looks = items.iter().map(|(id, item)| {
            // A run may have told of tests in it that the text does not show.
            let known = folder.find(id).filter(|known| !known.children.is_empty());
            results.look(id, known.unwrap_or(item))
        });
        let look = looks.reduce(|a, b| a.and(b))?;
        let (id, item) = items.first()?;
        let ran = matches!(look.state, State::Passed | State::Failed);
        Some(Mark {
            row: line as usize - 1,
            ids: items.iter().map(|(id, _)| id.clone()).collect(),
            name: item.name.clone().into(),
            state: look.state,
            // The run read the file, not the text of the tab.
            out_of_date: look.out_of_date || (modified && ran),
            skipped_in_code: skipped_in_code(id, item),
        })
    });
    let mut failures: Vec<FailedLine> = Vec::new();
    for id in results.failed(folder) {
        let Some(result) = results.of(&id) else {
            continue;
        };
        let Some(failure) = &result.failure else {
            continue;
        };
        let Some(line) = failed_line(&id, result, failure, path, items) else {
            continue;
        };
        let row = line.max(1) as usize - 1;
        if failures.iter().any(|f| f.row == row) {
            continue;
        }
        failures.push(FailedLine {
            row,
            text: failure.line().into(),
            out_of_date: result.out_of_date || modified,
            id,
        });
    }
    DocMarks {
        marks: marks.collect(),
        failures,
    }
}

/// The line of `path` that says why `id` failed (FR-011).
fn failed_line(
    id: &TestId,
    result: &TestResult,
    failure: &Failure,
    path: &Path,
    items: &[(TestId, Item)],
) -> Option<u32> {
    // The test as the text has it, or the one it is a case of.
    let own = items.iter().rfind(|(other, _)| {
        (&other.target, &other.package) == (&id.target, &id.package)
            && id.path.starts_with(&other.path)
    });
    let now = own.map(|(_, item)| item.line);
    match &failure.place {
        Some(place) if *place.file == *path => match now {
            // It moves with its test.
            Some(now) if result.line > 0 && place.line >= result.line => {
                Some(place.line - result.line + now)
            }
            _ => Some(place.line),
        },
        Some(_) => None,
        None => now,
    }
}

/// The strip left of the line numbers, and the failures after the lines.
pub(crate) fn column(
    id: DocId,
    column: Column,
    view: &FileView,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let shell = cx.entity().downgrade();
    let (state, blame, font_size) = (view.state.clone(), view.blame.clone(), view.font_size);
    canvas(
        move |_, window, cx| {
            let s = state.read(cx);
            let (Some(visible), within) = (s.visible_row_range(), s.input_bounds()) else {
                return (Vec::new(), Vec::new(), Bounds::default());
            };
            let height = s.line_height().unwrap_or(px(21.));
            let left = within.left();
            let row = |row: usize| s.row_bounds(row).filter(|_| visible.contains(&row));
            let bars: Vec<Bounds<Pixels>> = (column.agent_bars.iter())
                .filter_map(|rows| {
                    let rows = rows.start.max(visible.start)..rows.end.min(visible.end);
                    let all = rows.filter_map(row).reduce(|a, b| a.union(&b))?;
                    let width = px(theme::AGENT_LINE_BAR_WIDTH);
                    let size = gpui_kit::size(width, all.size.height);
                    Some(Bounds::new(point(left, all.top()), size))
                })
                .collect();
            let marks: Vec<_> = (column.marks.marks.iter())
                .filter_map(|mark| Some((row(mark.row)?.top(), mark)))
                .collect();
            let failures: Vec<_> = (column.marks.failures.iter())
                .filter_map(|failed| Some((row(failed.row)?, failed)))
                .collect();
            let mut tints = Vec::new();
            let mut drawn = Vec::new();
            window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                for (top, mark) in marks {
                    let mut mark = mark_button(id, mark, height, column.menu, &shell);
                    let at = point(left + px(theme::TEST_MARK_LEFT), top);
                    mark.prepaint_as_root(at, AvailableSpace::min_size(), window, cx);
                    drawn.push(mark);
                }
                for (bounds, failed) in failures {
                    if !failed.out_of_date {
                        tints.push(bounds);
                    }
                    let Some(end) = after_line(&state, &blame, failed.row, font_size, window, cx)
                    else {
                        continue;
                    };
                    let at = point(end.x + px(FAILURE_GAP), end.y);
                    let room = (within.right() - at.x).max(px(FAILURE_LEAST));
                    let mut text = failure_text(failed, height, room, font_size, &shell, cx);
                    text.prepaint_as_root(at, AvailableSpace::min_size(), window, cx);
                    drawn.push(text);
                }
            });
            (drawn, tints.into_iter().chain(bars).collect(), within)
        },
        |_, (drawn, boxes, within), window, cx| {
            window.with_content_mask(Some(ContentMask { bounds: within }), |window| {
                for bounds in boxes {
                    // The bar of agent lines is narrow, a row is not.
                    let tint = match bounds.size.width <= px(theme::AGENT_LINE_BAR_WIDTH) {
                        true => color(theme::SUCCESS),
                        false => gpui_kit::Rgba {
                            a: theme::FAILED_LINE_OPACITY,
                            ..color(theme::DANGER)
                        },
                    };
                    window.paint_quad(fill(bounds, tint));
                }
                for mut element in drawn {
                    element.paint(window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

fn mark_button(
    id: DocId,
    mark: &Mark,
    height: Pixels,
    menu: bool,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let picks: Vec<Pick> = mark.ids.iter().cloned().map(Pick::Item).collect();
    let state = state_text(mark.state, mark.out_of_date);
    let (run, right) = ((shell.clone(), picks.clone()), (shell.clone(), picks));
    let card = CardFor {
        shell: shell.clone(),
        name: mark.name.clone(),
        ids: mark.ids.clone(),
        skipped_in_code: mark.skipped_in_code,
        modified: Some(id),
    };
    div()
        .id(ElementId::Name(
            format!("test-mark-{}", mark.row + 1).into(),
        ))
        .w(px(theme::TEST_MARK_SIZE))
        .h(height)
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .role(Role::Button)
        .aria_label(format!("{}, {state}", mark.name))
        .child(state_icon(
            mark.state,
            mark.out_of_date,
            theme::TEST_MARK_SIZE,
        ))
        // The text below does not take it for a click on the line.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!mark.skipped_in_code, |this| {
            this.cursor_pointer()
                .on_click(move |_: &ClickEvent, window, cx| {
                    let (shell, picks) = &run;
                    shell
                        .update(cx, |shell, cx| shell.run_tests(picks.clone(), window, cx))
                        .ok();
                })
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let (shell, picks) = &right;
                shell
                    .update(cx, |shell, cx| {
                        shell.open_test_menu(picks.clone(), event.position, window, cx)
                    })
                    .ok();
            },
        )
        .when(!menu, |this| {
            this.hoverable_tooltip(move |_, cx| cx.new(|_| card.clone()).into())
        })
        .test_support()
        .into_any_element()
}

fn failure_text(
    failed: &FailedLine,
    height: Pixels,
    room: Pixels,
    font_size: f32,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> AnyElement {
    let card = CardFor {
        shell: shell.clone(),
        name: failed.id.path.last().cloned().unwrap_or_default().into(),
        ids: vec![failed.id.clone()],
        skipped_in_code: false,
        modified: None,
    };
    let token = match failed.out_of_date {
        true => theme::SUBTLE,
        false => theme::DANGER,
    };
    div()
        .id(ElementId::Name(
            format!("test-failure-{}", failed.row + 1).into(),
        ))
        .h(height)
        .max_w(room)
        .flex()
        .items_center()
        .aria_label(failed.text.clone())
        .font_family(Fonts::mono(cx))
        .text_size(theme::scaled(theme::TEXT_SM, font_size))
        .text_color(color(token))
        .child(div().min_w_0().truncate().child(failed.text.clone()))
        .hoverable_tooltip(move |_, cx| cx.new(|_| card.clone()).into())
        .test_support()
        .into_any_element()
}

/// What the mouse over a mark, a message or a row shows: the last result,
/// all of the reason, and what can be done.
#[derive(Clone)]
pub(crate) struct CardFor {
    pub shell: WeakEntity<Shell>,
    pub name: SharedString,
    pub ids: Vec<TestId>,
    pub skipped_in_code: bool,
    /// The tab whose edits put it out of date.
    pub modified: Option<DocId>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs() as i64)
}

/// "failed in 0.04s · 2 min ago".
fn result_text(result: &TestResult, out_of_date: bool) -> String {
    let at = result.at.duration_since(UNIX_EPOCH);
    let ago = age_ago(at.map_or(0, |d| d.as_secs() as i64), now());
    let time = result.time.map(|time| format!(" in {}", time_text(time)));
    let stale = if out_of_date {
        " \u{b7} out of date"
    } else {
        ""
    };
    let state = result.state.label();
    match result.state {
        State::Running => state.into(),
        _ => format!("{state}{} \u{b7} {ago}{stale}", time.unwrap_or_default()),
    }
}

impl Render for CardFor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(shell) = self.shell.upgrade() else {
            return div().into_any_element();
        };
        let shell = shell.read(cx);
        let tests = &shell.tests;
        let folder = self.ids.first().and_then(|id| tests.folder(&id.root));
        let modified = self
            .modified
            .is_some_and(|id| shell.editors.read(cx).is_modified(id));
        // The one of several targets that says the most.
        let id = (self.ids.iter()).min_by_key(|id| tests.results.of(id).map(|r| r.state));
        let own = self.ids.iter().find(|id| {
            let result = tests.results.of(id);
            result.is_some_and(|r| r.state == State::Failed)
        });
        let own = own.or(id.filter(|id| tests.results.of(id).is_some()));
        let result = own.and_then(|id| tests.results.of(id));
        let look = self.ids.iter().filter_map(|id| {
            let item = folder?.find(id)?;
            Some(tests.results.look(id, item))
        });
        let look = look.reduce(|a, b| a.and(b));
        let state = result.map(|r| r.state).or(look.map(|l| l.state));
        let state = state.unwrap_or_default();
        let out_of_date = result.map_or(look.is_some_and(|l| l.out_of_date), |r| r.out_of_date);
        let out_of_date =
            out_of_date || (modified && matches!(state, State::Passed | State::Failed));
        let text = match result {
            _ if self.skipped_in_code => "skipped in the code: remove that to run it".into(),
            Some(result) => result_text(result, out_of_date),
            None => state_text(state, out_of_date),
        };
        let failure = result.and_then(|r| r.failure.clone());
        let terminal = own.and_then(|id| shell.test_terminal(id));
        let target = own.map(|id| shell.send_target(&id.root, cx));
        let failed = own.filter(|_| failure.is_some()).cloned();

        let head = div()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .px(size(theme::SPACE_12))
            .py(size(9.))
            .child(state_icon(state, out_of_date, theme::TEST_MARK_SIZE))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(self.name.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(text.clone()),
            );
        let value = |label: &'static str, value: String, token: u32| {
            div()
                .flex()
                .child(
                    div()
                        .w(size(70.))
                        .flex_shrink_0()
                        .text_color(color(theme::MUTED))
                        .child(label),
                )
                .child(div().min_w_0().text_color(color(token)).child(value))
        };
        let label = match &failure {
            Some(failure) => format!("{}: {text}. {}", self.name, failure.message),
            None => format!("{}: {text}", self.name),
        };
        let link = |id: &'static str, label: &'static str, token: u32| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(token))
                .child(label)
        };
        div()
            .id("test-card")
            .role(Role::Status)
            .aria_label(label)
            .max_w(size(560.))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .font_family(cx.global::<Fonts>().ui.clone())
            .text_size(theme::text(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND))
            .child(head)
            .children(failure.map(|failure| {
                div()
                    .id("test-card-reason")
                    .max_h(size(280.))
                    .overflow_y_scroll()
                    .border_t_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .px(size(theme::SPACE_12))
                    .py(size(9.))
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .child(
                        div()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(failure.message),
                    )
                    .children(
                        failure
                            .expected
                            .map(|v| value("expected", v, theme::SUCCESS)),
                    )
                    .children(failure.actual.map(|v| value("actual", v, theme::DANGER)))
            }))
            .children(failed.map(|id| {
                let (again, send) = (id.clone(), id);
                let (run, show, hand) =
                    (self.shell.clone(), self.shell.clone(), self.shell.clone());
                let sends = target.as_ref().is_some_and(|t| t.is_ok());
                div()
                    .flex()
                    .gap(size(theme::SPACE_16))
                    .border_t_1()
                    .border_color(color(theme::BORDER_STRONG))
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_8))
                    .child(
                        link("test-card-run", "Run Again", theme::PRIMARY)
                            .on_click(move |_: &ClickEvent, window, cx| {
                                let picks = vec![Pick::Item(again.clone())];
                                run.update(cx, |shell, cx| shell.run_tests(picks, window, cx))
                                    .ok();
                            })
                            .test_support(),
                    )
                    .children(terminal.map(|terminal| {
                        link("test-card-output", "Show Output", theme::PRIMARY)
                            .on_click(move |_: &ClickEvent, window, cx| {
                                show.update(cx, |shell, cx| {
                                    shell.show_test_terminal(terminal, window, cx)
                                })
                                .ok();
                            })
                            .test_support()
                    }))
                    .child(
                        link("test-card-send", "Send to agent", theme::AGENT)
                            .map(|this| match sends {
                                true => this.on_click(move |_: &ClickEvent, window, cx| {
                                    let (root, ids) = (send.root.clone(), vec![send.clone()]);
                                    hand.update(cx, |shell, cx| {
                                        shell.send_tests_to_agent(&root, ids, window, cx)
                                    })
                                    .ok();
                                }),
                                false => this.opacity(theme::DISABLED_OPACITY).cursor_default(),
                            })
                            .test_support(),
                    )
                    .children(target.and_then(|t| t.err()).map(|why| {
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(why)
                    }))
            }))
            .test_support()
            .into_any_element()
    }
}

impl Shell {
    /// Parses the text of the file `only`, or of all open files, for its
    /// tests, once `rest` is over.
    pub(crate) fn refresh_test_marks(
        &mut self,
        only: Option<DocId>,
        rest: Duration,
        cx: &mut Context<Self>,
    ) {
        let docs: Vec<_> = (self.editors.read(cx).docs().iter())
            .filter(|doc| only.is_none_or(|only| only == doc.id))
            .map(|doc| (doc.id, doc.path.clone()))
            .collect();
        for (id, path) in docs {
            let folder = (self.tests.root_of(&path)).and_then(|root| self.tests.folder(root));
            let Some(folder) = folder.filter(|folder| folder.knows(&path)).cloned() else {
                self.set_test_items(id, Vec::new(), cx);
                continue;
            };
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(rest).await;
                let text = this.read_with(cx, |this, cx| this.editors.read(cx).text(id, cx));
                let Ok(Some(text)) = text else { return };
                let read = async move { folder.items_of(&path, &text) };
                let items = cx.background_executor().spawn(read).await;
                this.update(cx, |this, cx| this.set_test_items(id, items, cx))
                    .ok();
            });
            self.tests.marks.tasks.insert(id, task);
        }
    }

    fn set_test_items(&mut self, id: DocId, items: Vec<(TestId, Item)>, cx: &mut Context<Self>) {
        self.tests.marks.tasks.remove(&id);
        let old = self.tests.marks.items.get(&id);
        if old.map_or(items.is_empty(), |old| **old == items) {
            return;
        }
        let any = !items.is_empty();
        match any {
            true => self.tests.marks.items.insert(id, Arc::new(items)),
            false => self.tests.marks.items.remove(&id),
        };
        self.editors
            .update(cx, |editors, cx| editors.set_test_marks(id, any, cx));
        cx.notify();
    }

    /// Forgets the files that are closed, and reads those that were opened.
    pub(crate) fn test_marks_prune(&mut self, cx: &mut Context<Self>) {
        let editors = self.editors.read(cx);
        let marks = &mut self.tests.marks;
        marks.items.retain(|id, _| editors.doc(*id).is_some());
        marks.tasks.retain(|id, _| editors.doc(*id).is_some());
        (marks.drawn.borrow_mut()).retain(|id, _| editors.doc(*id).is_some());
        let new: Vec<DocId> = (editors.docs().iter())
            .map(|doc| doc.id)
            .filter(|id| !marks.items.contains_key(id) && !marks.tasks.contains_key(id))
            .collect();
        for id in new {
            self.refresh_test_marks(Some(id), Duration::ZERO, cx);
        }
    }

    /// A file was written: what was run before is out of date, before the
    /// folder is read again.
    pub(crate) fn tests_saved(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(path) = self.editors.read(cx).doc(id).map(|d| d.path.clone()) else {
            return;
        };
        let tests = &mut self.tests;
        let Some(root) = tests.root_of(&path).cloned() else {
            return;
        };
        if let Some(folder) = tests.folder(&root).cloned() {
            let changed = [(path, Some(SystemTime::now()))];
            tests.results.files_changed(&folder, &changed);
            tests.version += 1;
            cx.notify();
        }
    }

    /// What the tab `id` draws; `None` for a file without tests.
    pub(crate) fn test_marks_of(&self, id: DocId, cx: &App) -> Option<Column> {
        Some(Column {
            marks: self.doc_marks(id, cx)?,
            agent_bars: self.editors.read(cx).agent_bars(id, cx),
            menu: self.tests.view.has_menu(),
        })
    }

    fn doc_marks(&self, id: DocId, cx: &App) -> Option<Arc<DocMarks>> {
        let items = self.tests.marks.items.get(&id)?;
        let doc = self.editors.read(cx).doc(id)?;
        let (version, modified) = (self.tests.version, self.editors.read(cx).is_modified(id));
        let mut drawn = self.tests.marks.drawn.borrow_mut();
        if let Some(drawn) = drawn.get(&id)
            && (drawn.version, drawn.modified) == (version, modified)
            && Arc::ptr_eq(&drawn.items, items)
        {
            return Some(drawn.marks.clone());
        }
        let folder = self.tests.folder(self.tests.root_of(&doc.path)?)?;
        let marks = draw(folder, &self.tests.results, &doc.path, items, modified);
        let marks = Arc::new(marks);
        let made = Drawn {
            version,
            modified,
            items: items.clone(),
            marks: marks.clone(),
        };
        drawn.insert(id, made);
        Some(marks)
    }

    /// The rows of a tab that say why a test failed.
    pub(crate) fn test_failure_rows(&self, id: DocId, cx: &App) -> Vec<usize> {
        let marks = self.doc_marks(id, cx);
        marks.map_or(Vec::new(), |m| m.failures.iter().map(|f| f.row).collect())
    }

    /// Whether the file being shown has tests.
    pub(crate) fn file_has_tests(&self) -> bool {
        (self.active_doc()).is_some_and(|id| self.tests.marks.items.contains_key(&id))
    }

    /// Run Test at Cursor: the innermost test or group around it.
    pub(crate) fn run_test_at_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc() else { return };
        let Some(items) = self.tests.marks.items.get(&id) else {
            return;
        };
        let line = self.editors.read(cx).cursor_line(id, cx) + 1;
        let Some(found) = at_line(items, line) else {
            let text = "No test at the cursor";
            return crate::toast::show(crate::toast::Toast::note(text), window, cx);
        };
        // In each target that the file is in.
        let of = |id: &TestId| items.iter().find(|(i, _)| i == id).map(|(_, i)| i.line);
        let line = of(found);
        let picks = (items.iter())
            .filter(|(id, item)| id.path == found.path && Some(item.line) == line)
            .map(|(id, _)| Pick::Item(id.clone()))
            .collect();
        self.run_tests(picks, window, cx);
    }

    /// Run Tests in File.
    pub(crate) fn run_tests_in_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.active_doc() else { return };
        let Some(items) = self.tests.marks.items.get(&id) else {
            return;
        };
        let mut picks: Vec<TestId> = Vec::new();
        for (id, _) in items.iter() {
            let id = match id.target {
                TargetKind::File(_) => TestId {
                    path: Vec::new(),
                    ..id.clone()
                },
                _ => id.clone(),
            };
            let inside = |outer: &TestId| {
                (&outer.target, &outer.package) == (&id.target, &id.package)
                    && id.path.starts_with(&outer.path)
            };
            if !picks.iter().any(inside) {
                picks.push(id);
            }
        }
        self.run_tests(picks.into_iter().map(Pick::Item).collect(), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use coris_project::testing::TargetKind;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};

    use super::*;
    use crate::edit_commands::tests::{act, can, go, open, run, text, type_in};
    use crate::files::tests::{Opened, right_click, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::testing::tests::{
        FAILS, IGNORED, PASSES, api, asked, cargo, id, lib, open_tests, orders, pick, program,
        toasts, wait_tests,
    };
    use crate::testing::{RunTestAtCursor, RunTestsInFile};

    fn hover(cx: &mut TestAppContext, o: &Opened, id: &str) {
        let id = id.to_owned();
        let at = with(cx, o.window, move |w, _| w.find(id).bounds().center());
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(at, None, Modifiers::default());
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn mark(cx: &mut TestAppContext, o: &Opened, line: u32) -> String {
        label(cx, o.window, &format!("test-mark-{line}"))
    }

    /// US1.1, US1.5, FR-010, FR-012: every look, and the place in files that
    /// have tests only.
    #[gpui_kit::test]
    fn a_mark_stands_by_each_test_and_group_and_says_its_state(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "notes.txt");
        let text_left = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                let doc = s.editors.read(cx).doc(s.active_doc().unwrap()).unwrap();
                doc.state.read(cx).range_to_bounds(&(0..1)).unwrap().left()
            })
        };
        let plain = text_left(cx);
        open(cx, &o, "src/orders.rs");
        let wide = text_left(cx);
        assert!(wide > plain, "{wide:?} {plain:?}");
        for (line, name) in [
            (4, "tests, not run"),
            (6, "refunds_in_full, not run"),
            (11, "rejects_too_much, not run"),
            (18, "refunds_twice, skipped"),
        ] {
            assert_eq!(mark(cx, &o, line), name);
        }
        assert!(!present(cx, o.window, "test-mark-1"));

        cargo(&o, "", "sleep 30");
        pick(cx, &o, &[lib(&o, "orders::tests")]);
        open(cx, &o, "src/orders.rs");
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, running");
        assert_eq!(mark(cx, &o, 4), "tests, running");
        let root = o.proj();
        act(cx, &o, |s, _, cx| s.stop_tests(&root, cx));
        wait_tests(cx, &o);
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, not run");

        cargo(&o, &orders(), "exit 101");
        pick(cx, &o, &[lib(&o, "orders::tests")]);
        wait_tests(cx, &o);
        open(cx, &o, "src/orders.rs");
        assert_eq!(mark(cx, &o, 4), "tests, failed");
        assert_eq!(mark(cx, &o, 6), "refunds_in_full, passed");
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, failed");
        assert_eq!(mark(cx, &o, 18), "refunds_twice, skipped");
        assert_eq!(text_left(cx), wide, "a result does not move the code");

        // An edit that is not saved: the run read the file as it was.
        go(cx, &o, 1);
        type_in(cx, &o, "\n");
        cx.executor().advance_clock(EDIT_REST);
        cx.run_until_parked();
        assert_eq!(mark(cx, &o, 7), "refunds_in_full, passed, out of date");
        assert_eq!(mark(cx, &o, 19), "refunds_twice, skipped");
        // The failure goes down with its test.
        assert!(present(cx, o.window, "test-failure-14"));
        assert!(!present(cx, o.window, "test-failure-13"));
    }

    /// FR-010: blame, the bar of agent lines, a mark and a warning on one
    /// line, side by side.
    #[gpui_kit::test]
    fn a_mark_has_a_place_of_its_own(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "src/orders.rs");
        // The strip's left edge, the code's, and the mark's two.
        let places = |cx: &mut TestAppContext| {
            let shell = o.shell.clone();
            with(cx, o.window, move |w, cx| {
                w.render_frame(cx);
                let mark = w.find("test-mark-11").bounds();
                let shell = shell.read(cx);
                let editors = shell.editors.read(cx);
                let doc = editors.doc(shell.active_doc().unwrap()).unwrap();
                let state = doc.state.read(cx);
                let edge = state.input_bounds().left();
                let code = state.range_to_bounds(&(0..1)).unwrap().left();
                (edge, code - edge, mark.left() - edge, mark.right() - edge)
            })
        };
        let alone = places(cx);
        act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            let warning = vec![(10, coris_lsp::diagnostics::Severity::Warning)];
            s.editors.update(cx, |editors, cx| {
                editors.set_agent_lines(id, vec![3..5, 8..12], cx);
                editors.set_problem_rows(id, warning, cx);
            });
            s.blame.gutter = true;
            cx.notify();
        });
        let (edge, code, left, right) = places(cx);
        for (now, before) in [(code, alone.1), (left, alone.2), (right, alone.3)] {
            assert!((now - before).abs() < px(0.1), "{now:?} {before:?}");
        }
        // The bar is at the edge, and the warning after the strip.
        let bar = theme::AGENT_LINE_BAR_WIDTH;
        assert!(left >= px(bar), "{left:?}");
        assert!(right <= px(bar + theme::TEST_MARKS_WIDTH), "{right:?}");
        let blame = with(cx, o.window, |w, _| w.find("blame-gutter").bounds());
        assert!(blame.right() <= edge, "{blame:?} {edge:?}");
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, not run");
    }

    /// US1.2: only that test, from its mark, and the click leaves the text
    /// alone.
    #[gpui_kit::test]
    fn a_click_on_a_mark_runs_that_test(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "src/orders.rs");
        go(cx, &o, 3);
        cargo(&o, &program("unittests src/lib.rs", &[(PASSES, "ok")]), "");
        click(cx, o.window, "test-mark-6");
        wait_tests(cx, &o);
        assert_eq!(
            asked(&o),
            [format!(
                "test -p api --lib --no-fail-fast -- --exact {PASSES}"
            )]
        );
        open(cx, &o, "src/orders.rs");
        assert_eq!(mark(cx, &o, 6), "refunds_in_full, passed");
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, not run");
        let line = act(cx, &o, |s, _, cx| {
            s.editors.read(cx).cursor_line(s.active_doc().unwrap(), cx)
        });
        assert_eq!(line, 2);
        // The ignored one runs when it alone is asked for.
        click(cx, o.window, "test-mark-18");
        wait_tests(cx, &o);
        assert!(
            asked(&o)[1].ends_with(&format!("--include-ignored --exact {IGNORED}")),
            "{:?}",
            asked(&o)
        );
    }

    /// US1.3, US1.4, FR-011: by the line that failed, with all of it and
    /// what can be done in the card.
    #[gpui_kit::test]
    fn a_failure_stands_by_its_line_and_its_card_tells_all(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "src/orders.rs");
        let shown = text(cx, &o);
        click(cx, o.window, "test-mark-11");
        wait_tests(cx, &o);
        open(cx, &o, "src/orders.rs");
        assert_eq!(text(cx, &o), shown);
        assert_eq!(
            label(cx, o.window, "test-failure-13"),
            "expected 422, got 400"
        );
        let (failure, line) = with(cx, o.window, |w, _| {
            let of = |id: &'static str| w.find(id).bounds();
            (of("test-failure-13"), of("test-mark-11"))
        });
        assert!(failure.left() > line.right() && failure.top() > line.top());

        for from in ["test-failure-13", "test-mark-11"] {
            hover(cx, &o, "test-mark-18");
            hover(cx, &o, from);
            let card = label(cx, o.window, "test-card");
            assert!(card.starts_with("rejects_too_much: failed"), "{card}");
            assert!(card.ends_with("assertion `left == right` failed"), "{card}");
            assert!(present(cx, o.window, "test-card-output"));
            assert!(present(cx, o.window, "test-card-send"));
        }
        click(cx, o.window, "test-card-run");
        wait_tests(cx, &o);
        assert_eq!(asked(&o).len(), 2);

        // A click on it goes to the terminal that it ran in.
        open(cx, &o, "src/orders.rs");
        hover(cx, &o, "test-mark-11");
        click(cx, o.window, "test-card-output");
        let center = cx.update(|cx| o.shell.read(cx).center);
        assert_eq!(center, crate::CenterTab::Terminal);
    }

    /// FR-011: at the test when the line that failed is not in the folder.
    #[gpui_kit::test]
    fn a_failure_outside_the_folder_stands_by_the_test(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        cargo(
            &o,
            &orders().replace("src/orders.rs:13:9", "/rustc/lib.rs:1:1"),
            "exit 101",
        );
        open(cx, &o, "src/orders.rs");
        click(cx, o.window, "test-mark-11");
        wait_tests(cx, &o);
        open(cx, &o, "src/orders.rs");
        assert!(present(cx, o.window, "test-failure-11"));
        assert!(!present(cx, o.window, "test-failure-13"));
    }

    /// FR-009: a file of the package was written after the run.
    #[gpui_kit::test]
    fn a_saved_change_makes_results_out_of_date(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "src/orders.rs");
        pick(cx, &o, &[lib(&o, FAILS)]);
        wait_tests(cx, &o);
        write(&o.proj(), "src/lib.rs", "pub mod orders;\n");
        open(cx, &o, "src/lib.rs");
        type_in(cx, &o, "// x\n");
        act(cx, &o, |s, _, cx| {
            let doc = s.active_doc().unwrap();
            s.editors.update(cx, |e, cx| e.save(doc, cx)).ok();
        });
        open(cx, &o, "src/orders.rs");
        assert_eq!(mark(cx, &o, 11), "rejects_too_much, failed, out of date");
        assert!(present(cx, o.window, "test-failure-13"));
    }

    /// US1.6, `084` FR-002: the innermost around the cursor, and the file.
    #[gpui_kit::test]
    fn the_commands_run_the_test_at_the_cursor_and_the_file(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "notes.txt");
        assert!(!can(cx, &o, &RunTestAtCursor) && !can(cx, &o, &RunTestsInFile));
        open(cx, &o, "src/orders.rs");
        go(cx, &o, 13);
        run(cx, &o, RunTestAtCursor);
        wait_tests(cx, &o);
        assert!(
            asked(&o)[0].ends_with(&format!("--exact {FAILS}")),
            "{:?}",
            asked(&o)
        );
        open(cx, &o, "src/orders.rs");
        run(cx, &o, RunTestsInFile);
        wait_tests(cx, &o);
        assert_eq!(
            asked(&o)[1],
            "test -p api --lib --no-fail-fast -- orders::tests::"
        );
        open(cx, &o, "src/orders.rs");
        go(cx, &o, 1);
        run(cx, &o, RunTestAtCursor);
        assert_eq!(asked(&o).len(), 2);
        assert!(toasts(cx, &o).contains(&"No test at the cursor".to_owned()));
    }

    /// The menu of a mark, with the command for the clipboard.
    #[gpui_kit::test]
    fn a_right_click_on_a_mark_opens_its_menu(cx: &mut TestAppContext) {
        let o = open_tests(cx, api);
        open(cx, &o, "src/orders.rs");
        let items = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, _| {
                let items = w.find_all_by_role(Role::MenuItem);
                let names = items.iter().map(|i| {
                    let off = if i.disabled() == Some(true) { "-" } else { "" };
                    format!("{off}{}", i.label().unwrap_or_default())
                });
                names.collect::<Vec<_>>()
            })
        };
        right_click(cx, o.window, "test-mark-11");
        assert_eq!(items(cx), ["Run Test", "-Show Output", "Copy Command"]);
        crate::edit_commands::tests::press(cx, &o, "down");
        crate::edit_commands::tests::press(cx, &o, "enter");
        wait_tests(cx, &o);
        assert_eq!(asked(&o).len(), 1);

        open(cx, &o, "src/orders.rs");
        right_click(cx, o.window, "test-mark-11");
        let failed = ["Run Test", "Show Output", "-Send to agent", "Copy Command"];
        assert_eq!(items(cx), failed);
        for key in ["up", "enter"] {
            crate::edit_commands::tests::press(cx, &o, key);
        }
        let copied = cx.update(|cx| cx.read_from_clipboard().unwrap().text().unwrap());
        assert_eq!(copied, format!("cargo {}", asked(&o)[0]));
        assert_eq!(asked(&o).len(), 1);
    }

    /// A file that is in two targets has one mark, which runs both.
    #[gpui_kit::test]
    fn a_file_of_two_targets_has_one_mark(cx: &mut TestAppContext) {
        let o = open_tests(cx, |proj| {
            write(proj, "Cargo.toml", "[package]\nname = \"api\"\n");
            write(proj, "tests/common.rs", "#[test]\nfn shared() {}\n");
            write(proj, "tests/more.rs", "mod common;\n");
        });
        open(cx, &o, "tests/common.rs");
        assert_eq!(mark(cx, &o, 2), "shared, not run");
        click(cx, o.window, "test-mark-2");
        wait_tests(cx, &o);
        let all = asked(&o).join("\n");
        assert!(
            all.contains("--test common") && all.contains("--test more"),
            "{all}"
        );
        assert!(
            id(&o, TargetKind::Test("more".into()), "common::shared")
                .path
                .len()
                == 2
        );
    }
}
