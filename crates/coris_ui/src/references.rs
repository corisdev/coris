//! The References tab of the right sidebar (`019` US5, `References.dc.html`
//! @ `fca210c`): the places a language server gave for one symbol, by file.
//! The list itself is `coris_project::references`. The callers of a function
//! show there too (`078` US3, `PeekCalls.dc.html`), as the tree of
//! `coris_lsp::calls`.

use std::collections::HashMap;
use std::ops::Range;

use coris_lsp::Location;
use coris_lsp::calls::{Call, CallTree, Calls, Direction, RowId, RowKind};
use coris_project::listing::Listing;
use coris_project::references::{Asked, AskedKind, Place, ReferenceList, Row, nearest_word};
use coris_project::search::Query;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Role,
    ScrollStrategy, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    TestSupportExt as _, UniformListScrollHandle, Window, div, uniform_list,
};

use crate::editor::{DocId, offset_of};
use crate::files::FilesPanel;
use crate::git_panel::kind_color;
use crate::icons::{self, Codicon, codicon};
use crate::results_tab::ResultsTab;
use crate::search::{OpenMatch, group, highlighted, key, summary_link, trimmed};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{RightTab, Shell, sidebar};

pub enum ReferencesEvent {
    /// Show the place. `keep`: in a normal tab, not a preview. `leave`: the
    /// focus goes to the editor.
    Open {
        place: Place,
        keep: bool,
        leave: bool,
    },
    /// The same for a call of the tree.
    OpenCall {
        place: Location,
        keep: bool,
        leave: bool,
    },
    /// Ask this again (Refresh, an earlier search).
    Ask(Asked),
    /// A row of the tree waits for the calls of its function.
    AskCalls {
        row: RowId,
        call: Call,
        direction: Direction,
    },
    Cleared,
    /// "Send to agent" (`080`).
    Send,
    /// "Open in editor".
    OpenTab,
}

/// What the tab shows.
enum Shown {
    Places(ReferenceList),
    Calls(Tree),
}

struct Tree {
    tree: CallTree,
    /// The name of the folder of the function asked about.
    folder: String,
    /// One question for each row that waits; they go with the tree, which
    /// cancels them (`078` FR-006).
    asking: HashMap<RowId, Task<()>>,
}

pub struct ReferencesPanel {
    shown: Shown,
    /// Knows the git letters of files.
    files: Entity<FilesPanel>,
    /// What was asked in this window, the last one first. The tab's icon
    /// shows from the first list on.
    history: Vec<Asked>,
    /// The question being answered; a new one takes its place.
    pub(crate) asking: Option<Task<()>>,
    pub(crate) focus: FocusHandle,
    scroll: UniformListScrollHandle,
}

impl EventEmitter<ReferencesEvent> for ReferencesPanel {}

/// Why the title row's buttons are dimmed.
const NO_RESULTS: &str = "no results";

/// The line of rows that mix words with paths and code.
fn reference_line() -> gpui_kit::Pixels {
    let (height, text) = (theme::REFERENCES_LINE_HEIGHT, theme::TEXT_SM);
    theme::line(height, text).max(theme::code_line(height, text))
}

/// "Send to agent" under the summary.
fn send_link(cx: &mut Context<ReferencesPanel>) -> impl IntoElement + use<> {
    summary_link(
        "references-send-to-agent",
        "Send to agent",
        theme::AGENT,
        None,
    )
    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ReferencesEvent::Send)))
    .test_support()
}

/// The group of a row, whose dismiss button shows under the pointer.
const ROW: &str = "reference-row";

impl ReferencesPanel {
    pub fn new(files: Entity<FilesPanel>, cx: &mut Context<Self>) -> Self {
        cx.observe(&files, |this, _, cx| {
            if matches!(this.shown, Shown::Calls(_)) {
                cx.notify();
            }
        })
        .detach();
        Self {
            shown: Shown::Places(ReferenceList::default()),
            files,
            history: Vec::new(),
            asking: None,
            focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
        }
    }

    /// Whether a list was shown in this window: the icon bar has the tab.
    pub fn used(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn is_empty(&self) -> bool {
        matches!(&self.shown, Shown::Places(list) if list.is_empty())
    }

    /// The answer to `asked` takes the place of the list.
    pub fn show(&mut self, asked: Asked, places: Vec<Place>, cx: &mut Context<Self>) {
        self.replace(asked, Shown::Places(ReferenceList::new(places)), cx);
    }

    /// The calls of `root` take the place of the list; its first level is
    /// asked for. `folder` is the name of its folder.
    pub fn show_calls(&mut self, asked: Asked, root: Call, folder: String, cx: &mut Context<Self>) {
        let direction = match asked.kind {
            AskedKind::Called => Direction::Called,
            _ => Direction::Callers,
        };
        let tree = Tree {
            tree: CallTree::new(root.clone(), direction),
            folder,
            asking: HashMap::new(),
        };
        self.replace(asked, Shown::Calls(tree), cx);
        cx.emit(ReferencesEvent::AskCalls {
            row: CallTree::ROOT,
            call: root,
            direction,
        });
    }

    fn replace(&mut self, asked: Asked, shown: Shown, cx: &mut Context<Self>) {
        self.shown = shown;
        self.history
            .retain(|a| (a.kind, &a.name, &a.path) != (asked.kind, &asked.name, &asked.path));
        self.history.insert(0, asked);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Keeps the question of `row` until it is answered.
    fn wait_for_calls(&mut self, row: RowId, task: Task<()>) {
        if let Shown::Calls(t) = &mut self.shown {
            t.asking.insert(row, task);
        }
    }

    fn answer_calls(&mut self, row: RowId, answer: Result<Calls, String>, cx: &mut Context<Self>) {
        if let Shown::Calls(t) = &mut self.shown {
            t.tree.answer(row, answer);
            cx.notify();
        }
    }

    /// From the callers of a function to what it calls, and back.
    fn turn(&mut self, cx: &mut Context<Self>) {
        let (Shown::Calls(t), Some(asked)) = (&self.shown, self.history.first()) else {
            return;
        };
        let kind = match t.tree.direction() {
            Direction::Callers => AskedKind::Called,
            Direction::Called => AskedKind::Callers,
        };
        let asked = Asked {
            kind,
            ..asked.clone()
        };
        let (root, folder) = (t.tree.root().clone(), t.folder.clone());
        self.show_calls(asked, root, folder, cx);
    }

    /// Another workspace: nothing was asked in it yet.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.asking = None;
        self.clear(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.shown = Shown::Places(ReferenceList::default());
        cx.emit(ReferencesEvent::Cleared);
        cx.notify();
    }

    /// "Reference K of N" while the editor shows the open one's file.
    pub fn counter(&self, path: &std::path::Path) -> Option<(&'static str, usize, usize)> {
        let word = self.history.first()?.kind.one();
        let (file, at, count) = match &self.shown {
            Shown::Places(list) => {
                let (place, at) = list.opened()?;
                (place.root.join(&place.rel), at, list.len())
            }
            Shown::Calls(t) => {
                let (call, at, count) = t.tree.opened()?;
                (call.place().path.clone(), at, count)
            }
        };
        (file == path).then_some((word, at, count))
    }

    /// F4 and Shift F4.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        match &mut self.shown {
            Shown::Places(list) => {
                if let Some((f, r)) = list.step(forward) {
                    self.open(f, r, false, true, cx);
                }
            }
            Shown::Calls(t) => {
                if let Some(row) = t.tree.step(forward) {
                    self.open_call(row, false, true, cx);
                }
            }
        }
    }

    fn open(&mut self, f: usize, r: usize, keep: bool, leave: bool, cx: &mut Context<Self>) {
        let Shown::Places(list) = &mut self.shown else {
            return;
        };
        let place = list.open(f, r).clone();
        cx.emit(ReferencesEvent::Open { place, keep, leave });
        self.show_selected();
        cx.notify();
    }

    fn open_call(&mut self, row: RowId, keep: bool, leave: bool, cx: &mut Context<Self>) {
        let Shown::Calls(t) = &mut self.shown else {
            return;
        };
        if let Some(place) = t.tree.open(row).cloned() {
            cx.emit(ReferencesEvent::OpenCall { place, keep, leave });
        }
        self.show_selected();
        cx.notify();
    }

    /// Opens or folds a row of the tree, and asks for its calls the first
    /// time or when that failed.
    fn toggle_calls(&mut self, row: RowId, cx: &mut Context<Self>) {
        let Shown::Calls(t) = &mut self.shown else {
            return;
        };
        let direction = t.tree.direction();
        if let Some(call) = t.tree.toggle(row).cloned() {
            cx.emit(ReferencesEvent::AskCalls {
                row,
                call,
                direction,
            });
        }
        cx.notify();
    }

    fn show_selected(&self) {
        let at = match &self.shown {
            Shown::Places(list) => {
                let selected = list.selected();
                list.rows().iter().position(|r| Some(*r) == selected)
            }
            Shown::Calls(t) => {
                let selected = t.tree.selected();
                t.tree.rows().iter().position(|r| Some(r.id) == selected)
            }
        };
        if let Some(at) = at {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    fn dismiss(&mut self, row: Row, cx: &mut Context<Self>) {
        if let Shown::Places(list) = &mut self.shown {
            list.dismiss(row);
        }
        if self.is_empty() {
            self.clear(cx);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let list = match &mut self.shown {
            Shown::Places(list) => list,
            Shown::Calls(_) => return self.on_key_in_calls(key, cx),
        };
        let selected = list.selected();
        let collapsed = |f: usize| list.files()[f].collapsed;
        match (key, selected) {
            ("down", _) => list.select_beside(true),
            ("up", _) => list.select_beside(false),
            ("left", Some(Row::Reference(f, _))) => list.select(Row::File(f)),
            ("left", Some(Row::File(f))) if !collapsed(f) => list.toggle(f),
            ("right", Some(Row::File(f))) if collapsed(f) => list.toggle(f),
            ("enter", Some(Row::File(f))) => list.toggle(f),
            ("enter", Some(Row::Reference(f, r))) => self.open(f, r, false, true, cx),
            // The Delete key of a Mac keyboard is "backspace".
            ("delete" | "backspace", Some(row)) => self.dismiss(row, cx),
            _ => return,
        }
        self.show_selected();
        cx.stop_propagation();
        cx.notify();
    }

    fn on_key_in_calls(&mut self, key: &str, cx: &mut Context<Self>) {
        let Shown::Calls(Tree { tree, .. }) = &mut self.shown else {
            return;
        };
        let selected = tree.selected();
        let open = selected.and_then(|row| tree.is_open(row));
        match (key, selected) {
            ("down", _) => tree.select_beside(true),
            ("up", _) => tree.select_beside(false),
            ("left", Some(row)) if open == Some(true) => self.toggle_calls(row, cx),
            ("left", Some(row)) => {
                if let Some(above) = tree.parent(row) {
                    tree.select(above);
                }
            }
            ("right", Some(row)) if open == Some(false) => self.toggle_calls(row, cx),
            ("enter", Some(row)) if tree.call(row).is_some() => {
                self.open_call(row, false, true, cx)
            }
            // The row that says why there is no answer asks again.
            ("enter", Some(row)) => self.toggle_calls(row, cx),
            _ => return,
        }
        self.show_selected();
        cx.stop_propagation();
        cx.notify();
    }

    fn title_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let turn = match &self.shown {
            Shown::Places(_) => None,
            Shown::Calls(t) => Some(match t.tree.direction() {
                Direction::Callers => "Show What It Calls",
                Direction::Called => "Show Callers",
            }),
        };
        let turn = turn.map(|label| {
            sidebar::action("references-turn", label, Codicon::CallOutgoing)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.turn(cx)
                }))
                .test_support()
                .into_any_element()
        });
        let rest = [
            ("references-refresh", "Refresh", Codicon::Refresh),
            ("references-clear", "Clear", Codicon::ClearAll),
            ("references-collapse", "Collapse All", Codicon::CollapseAll),
        ]
        .into_iter()
        .map(|(id, label, icon)| {
            if self.is_empty() {
                return sidebar::disabled_action(id, label, icon, NO_RESULTS)
                    .test_support()
                    .into_any_element();
            }
            sidebar::action(id, label, icon)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    match icon {
                        Codicon::Refresh => {
                            if let Some(asked) = this.history.first() {
                                cx.emit(ReferencesEvent::Ask(asked.clone()));
                            }
                        }
                        Codicon::ClearAll => this.clear(cx),
                        _ => match &mut this.shown {
                            Shown::Places(list) => list.collapse_all(),
                            Shown::Calls(t) => t.tree.collapse_all(),
                        },
                    }
                    cx.notify();
                }))
                .test_support()
                .into_any_element()
        });
        turn.into_iter().chain(rest).collect()
    }

    fn render_row(&self, list: &ReferenceList, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let selected = list.selected() == Some(row);
        let (Row::File(f) | Row::Reference(f, _)) = row;
        let file = &list.files()[f];
        let place = file.place();
        let path = format!("{}/{}", place.folder, key(&place.rel));
        let name = place
            .rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (element, tip) = match row {
            Row::File(_) => (format!("reference-file-{path}"), path),
            Row::Reference(_, r) => (
                format!("reference-{path}-{r}"),
                format!("{name}:{}", file.references[r].place.line + 1),
            ),
        };
        let dismiss = sidebar::action(
            ElementId::Name(format!("{element}-dismiss").into()),
            "Dismiss (Delete)",
            Codicon::Close,
        )
        .when(!(selected && matches!(row, Row::Reference(..))), |this| {
            this.opacity(0.).group_hover(ROW, |s| s.opacity(1.))
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            window.focus(&this.focus, cx);
            this.dismiss(row, cx);
        }))
        .test_support();
        let tip = SharedString::from(tip);
        let line = sidebar::tree_row(usize::from(matches!(row, Row::Reference(..))))
            .id(ElementId::Name(element.into()))
            .group(ROW)
            .cursor_pointer()
            .role(Role::TreeItem)
            .aria_selected(selected)
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .map(|this| {
                if selected {
                    this.bg(color(theme::SELECTED))
                } else {
                    this.hover(|style| style.bg(color(theme::ELEVATED)))
                }
            });
        match row {
            Row::File(_) => {
                let dir = place.rel.parent().map(key).unwrap_or_default();
                let dir = if dir.is_empty() {
                    place.folder.clone()
                } else {
                    format!("{} \u{2022} {dir}", place.folder)
                };
                line.aria_expanded(!file.collapsed)
                    .child(sidebar::twisty(Some(!file.collapsed)))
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
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(dir),
                    )
                    .child(
                        sidebar::badge(file.references.len().to_string())
                            .group_hover(ROW, |s| s.opacity(0.)),
                    )
                    .child(div().flex_1())
                    .child(dismiss)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        if let Shown::Places(list) = &mut this.shown {
                            list.toggle(f);
                        }
                        cx.notify();
                    }))
            }
            Row::Reference(_, r) => {
                let place = &file.references[r].place;
                let (text, hit) = trimmed(&place.text, std::slice::from_ref(&place.hit));
                line.pl(size(theme::REFERENCE_LINE_INSET))
                    .text_color(color(theme::FOREGROUND))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .truncate()
                            .child(highlighted(&text, &hit)),
                    )
                    .child(dismiss)
                    // One click shows the place and leaves the focus in the
                    // list; the second goes to the editor.
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        window.focus(&this.focus, cx);
                        let twice = event.click_count() == 2;
                        this.open(f, r, twice, twice, cx)
                    }))
            }
        }
        .test_support()
        .into_any_element()
    }

    fn render_list(&self, list: &ReferenceList, cx: &mut Context<Self>) -> AnyElement {
        let mono = cx.global::<Fonts>().mono.clone();
        let asked = self.history.first();
        let name = asked.map(|a| a.name.clone()).unwrap_or_default();
        let kind = asked.map_or("", |a| a.kind.heading());
        let (count, files) = (list.len(), list.files().len());
        let count = format!(
            "{} {} in {} {} for ",
            group(count),
            if count == 1 { "result" } else { "results" },
            group(files),
            if files == 1 { "file" } else { "files" },
        );
        let rows = list.rows();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .pt(size(theme::SPACE_2))
                    .px(size(theme::SPACE_12))
                    .pb(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_SM))
                    .line_height(reference_line())
                    .text_color(color(theme::MUTED))
                    .child(
                        div()
                            .id("references-summary")
                            .aria_label(format!("{count}{name}"))
                            .flex()
                            .whitespace_nowrap()
                            .child(div().flex_shrink_0().child(count.replace(' ', "\u{a0}")))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(mono)
                                    .text_size(theme::code(theme::TEXT_SM))
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(name.clone()),
                            )
                            .test_support(),
                    )
                    .child(
                        div()
                            .flex()
                            .child(
                                summary_link(
                                    "references-open-in-editor",
                                    "Open in editor",
                                    theme::PRIMARY,
                                    None,
                                )
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(ReferencesEvent::OpenTab)
                                }))
                                .test_support(),
                            )
                            .child("\u{a0}-\u{a0}")
                            .child(send_link(cx)),
                    ),
            )
            .child(
                div()
                    .id("references-tree")
                    .role(Role::Tree)
                    .aria_label(format!("{kind} {name}"))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        uniform_list(
                            "references-list",
                            rows.len(),
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                let Shown::Places(list) = &this.shown else {
                                    return Vec::new();
                                };
                                rows[range]
                                    .iter()
                                    .map(|row| this.render_row(list, *row, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .flex_1()
                        .min_h_0(),
                    )
                    .test_support(),
            )
            .into_any_element()
    }

    /// The summary and the rows of the tree of calls.
    fn render_calls(&self, t: &Tree, cx: &mut Context<Self>) -> AnyElement {
        let files = self.files.read(cx);
        let changed = |path: &std::path::Path| !matches!(files.letter(path), Some(None));
        let summary = t.tree.summary(changed).filter(|(count, _)| *count > 0);
        let summary = summary.map(|(count, same)| {
            let what = match (t.tree.direction(), count) {
                (Direction::Callers, 1) => "caller",
                (Direction::Callers, _) => "callers",
                (Direction::Called, 1) => "function called",
                (Direction::Called, _) => "functions called",
            };
            let count = format!("{} {what}", group(count));
            match (t.tree.direction(), same) {
                (Direction::Called, _) | (_, 0) => count,
                (_, 1) => format!("{count} \u{b7} 1 in a file not changed"),
                (_, n) => format!("{count} \u{b7} {} in files not changed", group(n)),
            }
        });
        let count = t.tree.rows().len();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .children(summary.map(|summary| {
                div()
                    .flex()
                    .gap(size(theme::SPACE_8))
                    .flex_shrink_0()
                    .px(size(theme::SPACE_12))
                    .pb(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(
                        div()
                            .id("references-summary")
                            .aria_label(summary.clone())
                            .min_w_0()
                            .truncate()
                            .child(summary)
                            .test_support(),
                    )
                    .child(div().flex_shrink_0().child(send_link(cx)))
            }))
            .child(
                div()
                    .id("references-tree")
                    .role(Role::Tree)
                    .aria_label(self.title())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        uniform_list(
                            "references-list",
                            count,
                            cx.processor(move |this, range: Range<usize>, _, cx| {
                                let Shown::Calls(t) = &this.shown else {
                                    return Vec::new();
                                };
                                let rows = t.tree.rows();
                                range
                                    .filter_map(|n| Some((n, rows.get(n)?)))
                                    .map(|(n, row)| this.render_call(t, n, row, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .flex_1()
                        .min_h_0(),
                    )
                    .test_support(),
            )
            .into_any_element()
    }

    fn render_call(
        &self,
        t: &Tree,
        n: usize,
        row: &coris_lsp::calls::Row,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id;
        let selected = t.tree.selected() == Some(id);
        let name = |path: &std::path::Path| {
            let name = path.file_name().unwrap_or_default();
            name.to_string_lossy().into_owned()
        };
        let line = sidebar::tree_row(row.depth)
            .id(ElementId::Name(format!("call-{n}").into()))
            .role(Role::TreeItem)
            .aria_level(row.depth + 1)
            .aria_selected(selected)
            .cursor_pointer()
            .map(|this| {
                if selected {
                    this.bg(color(theme::SELECTED))
                } else {
                    this.hover(|style| style.bg(color(theme::ELEVATED)))
                }
            });
        let Some(call) = t.tree.call(id) else {
            let text = match &row.kind {
                RowKind::More => "and more".to_owned(),
                RowKind::Failed(reason) => reason.clone(),
                RowKind::None => {
                    let what = match t.tree.direction() {
                        Direction::Callers => "callers",
                        Direction::Called => "calls",
                    };
                    format!("No {what} found in {}", t.folder)
                }
                _ => "Asking\u{2026}".to_owned(),
            };
            let failed = matches!(row.kind, RowKind::Failed(_));
            return line
                .aria_label(text.clone())
                .text_color(color(theme::MUTED))
                .when(failed, |this| {
                    this.tooltip(|window, cx| Tooltip::new("Ask again").build(window, cx))
                })
                .child(sidebar::twisty(None))
                .child(div().min_w_0().truncate().child(text))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    if let Shown::Calls(t) = &mut this.shown {
                        t.tree.select(id);
                    }
                    this.toggle_calls(id, cx);
                }))
                .test_support()
                .into_any_element();
        };
        let again = row.kind == RowKind::Again;
        let place = call.place();
        let mut detail = format!("{}:{}", name(&place.path), place.line);
        if call.places.len() > 1 {
            detail.push_str(&format!(" \u{b7} {} calls", call.places.len()));
        }
        // Where the function itself is.
        let at = &call.at;
        let tip = SharedString::from(format!(
            "{} \u{b7} {}:{}",
            call.name,
            at.path.display(),
            at.line
        ));
        let label = match again {
            true => format!("{}, {detail}, again", call.name),
            false => format!("{}, {detail}", call.name),
        };
        let letter = self.files.read(cx).letter(&place.path).flatten();
        let label = match letter {
            Some((letter, _)) => format!("{label}, {letter}"),
            None => label,
        };
        let open = t.tree.is_open(id);
        let mono = cx.global::<Fonts>().mono.clone();
        line.aria_label(label)
            .when_some(open, |this, open| this.aria_expanded(open))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .child(
                sidebar::twisty(open)
                    .id(ElementId::Name(format!("call-{n}-twisty").into()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        if let Shown::Calls(t) = &mut this.shown {
                            t.tree.select(id);
                        }
                        this.toggle_calls(id, cx);
                    }))
                    .test_support(),
            )
            .when(!again, |this| {
                this.child(codicon(
                    Codicon::SymbolMethod,
                    theme::ICON_SIZE_SMALL,
                    theme::PURPLE,
                ))
            })
            .child(
                div()
                    .flex_shrink_0()
                    .font_family(mono)
                    .text_size(theme::code(theme::TEXT_REFERENCE_NAME))
                    .text_color(color(match again {
                        true => theme::MUTED,
                        false => theme::FOREGROUND_BRIGHT,
                    }))
                    .child(call.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(match again {
                        true => "again".to_owned(),
                        false => detail,
                    }),
            )
            .children(letter.map(|(letter, kind)| {
                div()
                    .flex_shrink_0()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(kind_color(kind)))
                    .child(letter.to_string())
            }))
            // As in the list: one click shows the call, the second goes there.
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                let twice = event.click_count() == 2;
                this.open_call(id, twice, twice, cx)
            }))
            .test_support()
            .into_any_element()
    }

    /// "References", or whose calls the tree has.
    fn title(&self) -> SharedString {
        match &self.shown {
            Shown::Places(_) => "References".into(),
            Shown::Calls(t) => {
                let kind = match t.tree.direction() {
                    Direction::Callers => AskedKind::Callers,
                    Direction::Called => AskedKind::Called,
                };
                format!("{} {}", kind.heading(), t.tree.root().name).into()
            }
        }
    }

    /// "No results" and the earlier searches.
    fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        let mono = cx.global::<Fonts>().mono.clone();
        div()
            .id("references-history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .pt(size(theme::SPACE_2))
                    .px(size(theme::SPACE_12))
                    .pb(size(theme::SPACE_8))
                    .text_size(theme::text(theme::TEXT_SM))
                    .line_height(reference_line())
                    .text_color(color(theme::MUTED))
                    .child("No results. Run an earlier search again:"),
            )
            .children(self.history.iter().enumerate().map(|(n, asked)| {
                let what = asked.kind.heading().to_lowercase();
                let tip = SharedString::from(format!("Find {what} {}", asked.name));
                let file = asked
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                sidebar::tree_row(0)
                    .id(ElementId::Name(format!("references-again-{n}").into()))
                    .pl(size(theme::SPACE_12))
                    .gap(size(theme::SPACE_7))
                    .cursor_pointer()
                    .hover(|style| style.bg(color(theme::ELEVATED)))
                    .role(Role::Button)
                    .aria_label(tip.clone())
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .child(codicon(
                        Codicon::History,
                        theme::TREE_CHEVRON_SIZE,
                        theme::MUTED,
                    ))
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_REFERENCE_NAME))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(asked.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(format!("{file}:{}", asked.line + 1)),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.emit(ReferencesEvent::Ask(this.history[n].clone()))
                    }))
                    .test_support()
            }))
            .test_support()
            .into_any_element()
    }
}

impl Render for ReferencesPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = self.title_actions(cx);
        div()
            .id("references-view")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(sidebar::title_row(self.title(), actions))
            .child(match &self.shown {
                Shown::Places(list) if list.is_empty() => self.render_history(cx),
                Shown::Places(list) => self.render_list(list, cx),
                Shown::Calls(tree) => self.render_calls(tree, cx),
            })
            .test_support()
    }
}

impl Shell {
    pub(crate) fn on_references(
        &mut self,
        event: &ReferencesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ReferencesEvent::Open { place, keep, leave } => {
                self.open_reference(place, *keep, window, cx);
                if !leave {
                    let focus = self.references.read(cx).focus.clone();
                    window.focus(&focus, cx);
                }
            }
            ReferencesEvent::OpenCall { place, keep, leave } => {
                let places = self.lsp_places(vec![place.clone()], cx);
                for place in places {
                    self.open_reference(&place, *keep, window, cx);
                }
                if !leave {
                    let focus = self.references.read(cx).focus.clone();
                    window.focus(&focus, cx);
                }
            }
            ReferencesEvent::AskCalls {
                row,
                call,
                direction,
            } => self.ask_calls(*row, call, *direction, cx),
            ReferencesEvent::Ask(asked) => self.ask_again(asked.clone(), window, cx),
            ReferencesEvent::Send => {
                if let Some(listing) = self.references_listing(cx) {
                    self.send_results(&listing, window, cx);
                }
            }
            ReferencesEvent::OpenTab => {
                let asked = self.references.read(cx).history.first().cloned();
                if let Some(listing) = self.references_listing(cx) {
                    self.open_results(listing, asked, window, cx);
                }
            }
            ReferencesEvent::Cleared => self
                .editors
                .update(cx, |editors, cx| editors.clear_matches(true, cx)),
        }
    }

    /// A copy of what the References tab shows: the places, or the calls of
    /// the first level of a tree. Those of deeper levels are not of the
    /// function asked about (`080` R1).
    fn references_listing(&self, cx: &App) -> Option<Listing> {
        let panel = self.references.read(cx);
        let asked = panel.history.first()?;
        let listing = match &panel.shown {
            Shown::Places(list) => list.listing(asked, false),
            Shown::Calls(t) => {
                let (calls, more) = t.tree.direct()?;
                let places = calls.iter().flat_map(|c| c.places.clone()).collect();
                ReferenceList::new(self.lsp_places(places, cx)).listing(asked, more)
            }
        };
        (!listing.is_empty()).then_some(listing)
    }

    fn ask_calls(&mut self, row: RowId, call: &Call, to: Direction, cx: &mut Context<Self>) {
        let asked = self.lsp.read(cx).registry.calls(call, to);
        let Some(asked) = asked else {
            let gone = Err(format!("{} is not ready", call.server.server));
            self.references
                .update(cx, |r, cx| r.answer_calls(row, gone, cx));
            return;
        };
        // The lines of a thousand files may be read for it.
        let asked = cx.background_executor().spawn(asked);
        self.references.update(cx, |r, cx| {
            let task = cx.spawn(async move |this, cx| {
                let answer = asked.await;
                this.update(cx, |r, cx| r.answer_calls(row, answer, cx))
                    .ok();
            });
            r.wait_for_calls(row, task);
        });
    }

    /// Opens a place as a search result opens (`010` US2), counted among
    /// the references.
    fn open_reference(
        &mut self,
        place: &Place,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_references = true;
        let path = place.root.join(&place.rel);
        let query = Query {
            text: place.text[place.hit.clone()].to_owned(),
            match_case: true,
            whole_word: true,
            regex: false,
        };
        let Ok(matcher) = query.matcher() else { return };
        let from = self.references.read(cx).history.first().cloned();
        if let Some(from) = from.filter(|_| place.read_only) {
            self.lsp_adopt(&from.path, &path, cx);
        }
        let found = OpenMatch {
            path: path.clone(),
            line: place.line,
            column: place.column,
            matcher,
            keep,
            leave: true,
        };
        self.open_match(found, window, cx);
        let shown = |id: &DocId| {
            self.editors
                .read(cx)
                .doc(*id)
                .is_some_and(|d| d.path == path)
        };
        let Some(id) = self.active_doc().filter(shown) else {
            return;
        };
        self.editors.update(cx, |editors, cx| {
            editors.mark_references(id);
            if place.read_only {
                editors.set_read_only(id, cx);
            }
        });
    }

    /// Asks once more where the word is now. A closed file opens first, as a
    /// preview: a server answers only for open files.
    fn ask_again(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(offset) = self.asked_offset(&asked, true, window, cx) {
            self.lsp_ask(asked, offset, crate::lsp::Show::Again, window, cx);
        }
    }

    /// Where the word of `asked` is now in its file, which opens as a preview
    /// when it is closed, shown or behind what the center shows.
    fn asked_offset(
        &mut self,
        asked: &Asked,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if self.editors.read(cx).find(&asked.path).is_none() {
            let old = self.preview_tabs(self.groups.focused(), cx);
            let opened = self.editors.update(cx, |editors, cx| {
                editors.open_preview(&asked.path, &old, window, cx)
            });
            match opened {
                Ok(id) if show => self.select_doc(id, window, cx),
                Ok(_) => self.sync_doc_watches(cx),
                Err(e) => {
                    crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
                    return None;
                }
            }
            self.lsp_sync_docs(cx);
        }
        let editors = self.editors.read(cx);
        let doc = editors.find(&asked.path).and_then(|id| editors.doc(id))?;
        let text = doc.state.read(cx).value();
        let offset = offset_of(&text, asked.line, asked.column);
        Some(nearest_word(&text, offset, &asked.name).unwrap_or(offset))
    }

    /// Refresh in a results tab (`080` R6): the answer goes to that tab only,
    /// which keeps its text when there is none.
    pub(crate) fn ask_for_tab(
        &mut self,
        tab: &Entity<ResultsTab>,
        asked: &Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offset) = self.asked_offset(asked, false, window, cx) else {
            return;
        };
        let Some(request) = self.lsp_places_of(asked, offset, cx) else {
            let text = "No language server answers for this file";
            crate::toast::show(crate::toast::Toast::note(text), window, cx);
            return;
        };
        let (asked, view) = (asked.clone(), tab.downgrade());
        let asking = cx.spawn_in(window, async move |this, cx| {
            let found = request.await;
            this.update_in(cx, |this, window, cx| {
                let listing = match found {
                    Ok(found) if found.is_empty() => {
                        this.say_none_found(&asked, window, cx);
                        None
                    }
                    Ok(found) => {
                        let places = this.lsp_places(found, cx);
                        Some(ReferenceList::new(places).listing(&asked, false))
                    }
                    Err(e) => {
                        crate::toast::show(crate::toast::Toast::error(e), window, cx);
                        None
                    }
                };
                view.update(cx, |tab, cx| tab.answer(listing, cx)).ok();
            })
            .ok();
        });
        tab.update(cx, |tab, cx| tab.wait_for(asking, cx));
    }

    /// Whether F4 goes through the references: they were used last, or the
    /// search has nothing.
    pub(crate) fn steps_references(&self, cx: &App) -> bool {
        !self.references.read(cx).is_empty()
            && (self.step_references || self.search.read(cx).is_empty())
    }

    /// Another workspace takes the window: its References tab goes.
    pub(crate) fn reset_references(&mut self, cx: &mut Context<Self>) {
        self.references.update(cx, |r, cx| r.reset(cx));
        self.step_references = false;
        if self.right == RightTab::References {
            self.right = RightTab::Files;
        }
    }
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Position;
    use serde_json::{Value, json};

    use super::*;
    use crate::edit_commands::tests::commit;
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::lsp::tests::{
        act, fake_only, here, keys, list_focused, open, open_at, open_lsp, received, relaunch, wait,
    };

    const PREPARE: &str = "textDocument/prepareCallHierarchy";
    const INCOMING: &str = "callHierarchy/incomingCalls";
    const OUTGOING: &str = "callHierarchy/outgoingCalls";

    fn at(line: u32, start: u32, end: u32) -> Value {
        json!({ "start": { "line": line, "character": start },
                "end": { "line": line, "character": end } })
    }

    /// The function `name` of `rel`, declared on `line`.
    fn item(o: &Opened, rel: &str, name: &str, line: u32) -> Value {
        let selection = at(line, 3, 3 + name.len() as u32);
        json!({ "name": name, "kind": 12, "range": at(line, 0, 40), "selectionRange": selection,
                "uri": format!("file://{}", o.proj().join(rel).display()) })
    }

    /// a.txt declares refund. order (b.txt) calls it twice, hook (c.txt)
    /// once, and router (c.txt) calls order. The cursor is on refund.
    fn open_calls(
        cx: &mut TestAppContext,
        edit: impl FnOnce(&Opened, &mut Script),
    ) -> (Opened, Script) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        write(&o.proj(), "a.txt", "fn refund() {}\nend\n");
        write(
            &o.proj(),
            "b.txt",
            "fn order() {\n    refund();\n    refund();\n}\n",
        );
        write(
            &o.proj(),
            "c.txt",
            "fn router() {\n    order();\n}\nfn hook() { refund(); }\n",
        );
        let mut capabilities = Script::default_capabilities();
        capabilities["callHierarchyProvider"] = json!(true);
        let mut script = Script {
            capabilities: Some(capabilities),
            ..Script::default()
        }
        .reply(PREPARE, json!([item(&o, "a.txt", "refund", 0)]))
        .reply(
            OUTGOING,
            json!([{ "to": item(&o, "c.txt", "router", 0), "fromRanges": [at(0, 3, 9)] }]),
        );
        let first = json!([
            { "from": item(&o, "b.txt", "order", 0), "fromRanges": [at(1, 4, 10), at(2, 4, 10)] },
            { "from": item(&o, "c.txt", "hook", 3), "fromRanges": [at(3, 12, 18)] }]);
        let second =
            json!([{ "from": item(&o, "c.txt", "router", 0), "fromRanges": [at(1, 4, 9)] }]);
        script
            .calls
            .insert(INCOMING.into(), vec![first.clone(), second]);
        script.replies.insert(INCOMING.into(), first);
        edit(&o, &mut script);
        relaunch(cx, &o, &script);
        open_at(cx, &o, &script, "a.txt", Position::new(0, 5));
        (o, script)
    }

    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        (0..)
            .map_while(|n| {
                let id = format!("call-{n}");
                present(cx, o.window, &id).then(|| label(cx, o.window, &id))
            })
            .collect()
    }

    fn wait_rows(cx: &mut TestAppContext, o: &Opened, expected: &[&str]) {
        let mut last = Vec::new();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < until {
            cx.run_until_parked();
            last = rows(cx, o);
            if last == expected {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(last, expected);
    }

    fn note(cx: &mut TestAppContext, o: &Opened) -> String {
        wait(cx, "the note", |cx| present(cx, o.window, "code-note"));
        label(cx, o.window, "code-note")
    }

    const FIRST: [&str; 2] = ["order, b.txt:2 \u{b7} 2 calls", "hook, c.txt:4"];

    /// US3.1–3.4: two levels, each asked for when its row opens.
    #[gpui_kit::test]
    fn callers_open_level_by_level_and_lead_to_the_call(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, |_, _| {});
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &FIRST);
        assert_eq!(label(cx, o.window, "references-tree"), "Callers of refund");
        assert_eq!(label(cx, o.window, "references-summary"), "2 callers");
        assert!(list_focused(cx, &o));
        assert_eq!(script.recorder.with(INCOMING).len(), 1);

        click(cx, o.window, "call-0-twisty");
        let opened = [FIRST[0], "router, c.txt:2", FIRST[1]];
        wait_rows(cx, &o, &opened);
        assert_eq!(script.recorder.with(INCOMING).len(), 2);
        // Folded and opened again, nothing is asked.
        keys(cx, &o, "left");
        assert_eq!(rows(cx, &o), FIRST);
        keys(cx, &o, "right");
        assert_eq!(rows(cx, &o), opened);
        assert_eq!(script.recorder.with(INCOMING).len(), 2);

        // A click shows the call and leaves the keys in the tree.
        click(cx, o.window, "call-0");
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(1, 4)));
        assert!(list_focused(cx, &o));
        assert_eq!(label(cx, o.window, "match-counter"), "Caller 1 of 3");
        keys(cx, &o, "f4");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(1, 4)));
        assert!(!list_focused(cx, &o));
        keys(cx, &o, "shift-f4");
        keys(cx, &o, "shift-f4");
        assert_eq!(here(cx, &o), ("c.txt".into(), Position::new(3, 12)));
        assert_eq!(script.recorder.with(INCOMING).len(), 2, "F4 opens no row");

        // What it calls, at the place of the call, and back.
        click(cx, o.window, "references-turn");
        wait_rows(cx, &o, &["router, a.txt:1"]);
        assert_eq!(label(cx, o.window, "references-tree"), "Called by refund");
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "1 function called"
        );
        click(cx, o.window, "references-turn");
        wait_rows(cx, &o, &FIRST);
        click(cx, o.window, "references-clear");
        assert!(present(cx, o.window, "references-again-1"));
    }

    /// `080` US1.6: places, and the first level of the calls only.
    #[gpui_kit::test]
    fn the_places_and_the_first_calls_can_be_sent(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, |o, script| {
            let place = crate::lsp::tests::place(&o.proj().join("b.txt"), 1, 4, 10);
            script
                .replies
                .insert("textDocument/references".into(), json!([place]));
        });
        let sent = |cx: &mut TestAppContext| {
            click(cx, o.window, "references-send-to-agent");
            let task = cx.update(|cx| {
                let draft = o.shell.read(cx).draft.clone().expect("a draft");
                draft.read(cx).task.clone()
            });
            let text = cx.update(|cx| task.read(cx).value().to_string());
            act(cx, &o, |_, w, cx| {
                task.update(cx, |task, cx| task.set_value("", w, cx))
            });
            text
        };
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &FIRST);
        click(cx, o.window, "call-0-twisty");
        wait_rows(cx, &o, &[FIRST[0], "router, c.txt:2", FIRST[1]]);
        assert_eq!(
            sent(cx),
            "Callers of refund: 3 in 2 files\n\n```\nb.txt\n2: refund();\n3: refund();\n\
             c.txt\n4: fn hook() { refund(); }\n```\n"
        );
        open_at(cx, &o, &script, "a.txt", Position::new(0, 5));
        act(cx, &o, |s, w, cx| {
            s.lsp_go_to(AskedKind::References, crate::lsp::Show::List, w, cx)
        });
        wait(cx, "the references", |cx| {
            present(cx, o.window, "reference-file-proj/b.txt")
        });
        assert_eq!(
            sent(cx),
            "References to refund: 1 in 1 file\n\n```\nb.txt\n2: refund();\n```\n"
        );
    }

    /// `080` US3: a tab of places keeps them, asks again by itself, and keeps
    /// its text without an answer.
    #[gpui_kit::test]
    fn a_tab_of_places_asks_again_and_keeps_its_text(cx: &mut TestAppContext) {
        const REFERENCES: &str = "textDocument/references";
        let (o, script) = open_calls(cx, |o, script| {
            let place = |rel: &str, line, start| {
                crate::lsp::tests::place(&o.proj().join(rel), line, start, start + 6)
            };
            let first = json!([place("b.txt", 1, 4)]);
            let second = json!([place("b.txt", 1, 4), place("c.txt", 3, 12)]);
            script.calls.insert(REFERENCES.into(), vec![first, second]);
        });
        act(cx, &o, |s, w, cx| {
            s.lsp_go_to(AskedKind::References, crate::lsp::Show::List, w, cx)
        });
        wait(cx, "the references", |cx| {
            present(cx, o.window, "reference-file-proj/b.txt")
        });
        click(cx, o.window, "references-open-in-editor");
        let title = label(cx, o.window, "center-tab-results-0");
        assert_eq!(title, "References: refund");
        assert_eq!(
            label(cx, o.window, "results-heading"),
            "References to refund"
        );
        assert_eq!(label(cx, o.window, "results-counts"), "1 result in 1 file");
        click(cx, o.window, "results-refresh");
        wait(cx, "the second answer", |cx| {
            label(cx, o.window, "results-counts") == "2 results in 2 files"
        });
        assert_eq!(script.recorder.with(REFERENCES).len(), 2);
        assert!(!present(cx, o.window, "reference-file-proj/c.txt"));

        // Enter opens the place, marked.
        click(cx, o.window, "results-row-1");
        keys(cx, &o, "enter");
        assert_eq!(here(cx, &o), ("b.txt".into(), Position::new(1, 4)));
        act(cx, &o, |s, w, cx| s.go_back(w, cx));

        // A server that does not offer it.
        let mut capabilities = Script::default_capabilities();
        capabilities["referencesProvider"] = json!(false);
        let without = Script {
            capabilities: Some(capabilities),
            ..Script::default()
        };
        relaunch(cx, &o, &without);
        open(cx, &o, "a.txt");
        act(cx, &o, |s, w, cx| s.go_back(w, cx));
        wait(cx, "the message", |cx| {
            click(cx, o.window, "results-refresh");
            let texts = with(cx, o.window, |w, cx| crate::toast::texts(w, cx));
            texts.contains(&"No language server answers for this file".to_owned())
        });
        let counts = label(cx, o.window, "results-counts");
        assert_eq!(counts, "2 results in 2 files");
    }

    /// US3.5, US3.7.
    #[gpui_kit::test]
    fn a_function_that_calls_itself_and_one_without_callers(cx: &mut TestAppContext) {
        let (o, _) = open_calls(cx, |o, script| {
            let own =
                json!([{ "from": item(o, "a.txt", "refund", 0), "fromRanges": [at(1, 0, 3)] }]);
            script.calls.insert(INCOMING.into(), vec![own, json!([])]);
        });
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &["refund, a.txt:2, again"]);
        assert!(
            !present(cx, o.window, "call-0-twisty") || {
                keys(cx, &o, "down");
                keys(cx, &o, "right");
                rows(cx, &o) == ["refund, a.txt:2, again"]
            }
        );
        click(cx, o.window, "references-refresh");
        wait_rows(cx, &o, &["No callers found in proj"]);
        assert!(!present(cx, o.window, "references-summary"));
        assert!(list_focused(cx, &o));
    }

    /// US3.6: the letters say which callers are in files with changes.
    #[gpui_kit::test]
    fn callers_carry_the_git_letter_of_their_file(cx: &mut TestAppContext) {
        let (o, _) = open_calls(cx, |_, _| {});
        commit(&o.proj());
        write(
            &o.proj(),
            "b.txt",
            "fn order() {\n    refund();\n    refund(1);\n}\n",
        );
        act(cx, &o, |s, _, cx| s.files.update(cx, |f, cx| f.refresh(cx)));
        wait(cx, "the letters", |cx| {
            cx.update(|cx| o.shell.read(cx).files.read(cx).letter_count("proj") >= 1)
        });
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &["order, b.txt:2 \u{b7} 2 calls, M", FIRST[1]]);
        assert_eq!(
            label(cx, o.window, "references-summary"),
            "2 callers \u{b7} 1 in a file not changed"
        );
    }

    /// US3.8, FR-005: the list stays, and the Search view keeps its own.
    #[gpui_kit::test]
    fn outside_a_function_the_list_stays(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, |o, script| {
            let refund = json!([item(o, "a.txt", "refund", 0)]);
            script.replies.insert(PREPARE.into(), json!(null));
            script.calls.insert(PREPARE.into(), vec![refund]);
        });
        act(cx, &o, |s, w, cx| {
            s.search
                .update(cx, |search, cx| search.set_query("order", w, cx))
        });
        wait(cx, "the search", |cx| {
            cx.update(|cx| !o.shell.read(cx).search.read(cx).is_empty())
        });
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &FIRST);
        open_at(cx, &o, &script, "a.txt", Position::new(1, 1));
        act(cx, &o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            state.update(cx, |s, cx| s.focus(w, cx));
        });
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note(cx, &o), "No function here");
        assert_eq!(rows(cx, &o), FIRST);
        assert!(cx.update(|cx| !o.shell.read(cx).search.read(cx).is_empty()));
    }

    /// FR-006: a new list cancels what the tree still waits for.
    #[gpui_kit::test]
    fn a_new_list_cancels_the_levels_that_wait(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, |o, script| {
            script.hang = vec![INCOMING.into()];
            let place = crate::lsp::tests::place(&o.proj().join("b.txt"), 1, 4, 10);
            script
                .replies
                .insert("textDocument/references".into(), json!([place]));
        });
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &["Asking\u{2026}"]);
        received(cx, &script, INCOMING, 1);
        assert!(script.recorder.with("$/cancelRequest").is_empty());
        act(cx, &o, |s, w, cx| {
            s.lsp_go_to(AskedKind::References, crate::lsp::Show::List, w, cx)
        });
        received(cx, &script, "$/cancelRequest", 1);
        wait(cx, "the references", |cx| {
            present(cx, o.window, "reference-file-proj/b.txt")
        });
    }

    /// FR-007: results stay when a file changes; a click still opens
    /// the file, and Refresh asks again.
    #[gpui_kit::test]
    fn results_stay_after_a_change_until_refresh(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, |_, _| {});
        keys(cx, &o, "shift-alt-h");
        wait_rows(cx, &o, &FIRST);
        write(
            &o.proj(),
            "c.txt",
            "// new\nfn router() {\n    order();\n}\nfn hook() { refund(); }\n",
        );
        click(cx, o.window, "call-1");
        assert_eq!(rows(cx, &o), FIRST);
        assert_eq!(here(cx, &o).0, "c.txt");
        assert_eq!(label(cx, o.window, "match-counter"), "Caller 2 of 2");
        click(cx, o.window, "references-refresh");
        received(cx, &script, INCOMING, 2);
        received(cx, &script, PREPARE, 2);
        assert_eq!(here(cx, &o).0, "c.txt");
    }

    /// The reasons of `contracts/commands.md`, and FR-009.
    #[gpui_kit::test]
    fn without_an_answer_a_note_says_why_and_nothing_starts(cx: &mut TestAppContext) {
        let (o, _) = open_calls(cx, |_, script| script.capabilities = None);
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note(cx, &o), "fake cannot list callers");
        assert!(!present(cx, o.window, "right-tab-References"));

        let (o, _) = open_calls(cx, |_, _| {});
        write(&o.proj(), "a.log", "refund\n");
        open(cx, &o, "a.log");
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note(cx, &o), "No language server for this file");

        let starting = Script {
            hang: vec!["initialize".into()],
            ..Script::default()
        };
        let o = open_lsp(cx, fake_only(), true, &starting);
        open(cx, &o, "a.txt");
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note(cx, &o), "fake is not ready");

        let off = Script::default();
        let o = crate::lsp::tests::open_off(cx, json!({}), &off);
        open(cx, &o, "a.txt");
        keys(cx, &o, "shift-alt-h");
        assert_eq!(note(cx, &o), "Language servers are off for proj");
        assert!(off.recorder.with("initialize").is_empty(), "nothing starts");
    }
}
