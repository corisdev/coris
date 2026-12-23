//! The References tab of the right sidebar (`019` US5, `References.dc.html`
//! @ `fca210c`): the places a language server gave for one symbol, by file.
//! The list itself is `coris_project::references`.

use std::ops::Range;

use coris_project::references::{Asked, AskedKind, Place, ReferenceList, Row, nearest_word};
use coris_project::search::Query;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, EventEmitter, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, Role, ScrollStrategy, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, TestSupportExt as _,
    UniformListScrollHandle, Window, div, uniform_list,
};

use crate::editor::{DocId, offset_of};
use crate::icons::{self, Codicon, codicon};
use crate::search::{OpenMatch, group, highlighted, inert_link, key, trimmed};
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
    /// Ask this again (Refresh, an earlier search).
    Ask(Asked),
    Cleared,
}

pub struct ReferencesPanel {
    list: ReferenceList,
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

/// The group of a row, whose dismiss button shows under the pointer.
const ROW: &str = "reference-row";

impl ReferencesPanel {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            list: ReferenceList::default(),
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
        self.list.is_empty()
    }

    /// The answer to `asked` takes the place of the list.
    pub fn show(&mut self, asked: Asked, places: Vec<Place>, cx: &mut Context<Self>) {
        self.list = ReferenceList::new(places);
        self.history
            .retain(|a| (a.kind, &a.name, &a.path) != (asked.kind, &asked.name, &asked.path));
        self.history.insert(0, asked);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Another workspace: nothing was asked in it yet.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.history.clear();
        self.asking = None;
        self.clear(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.list = ReferenceList::default();
        cx.emit(ReferencesEvent::Cleared);
        cx.notify();
    }

    /// "Reference K of N" while the editor shows the open one's file.
    pub fn counter(&self, path: &std::path::Path) -> Option<(&'static str, usize, usize)> {
        let (place, at) = self.list.opened()?;
        let word = match self.history.first()?.kind {
            AskedKind::References => "Reference",
            AskedKind::Definitions => "Definition",
        };
        (place.root.join(&place.rel) == path).then_some((word, at, self.list.len()))
    }

    /// F4 and Shift F4.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some((f, r)) = self.list.step(forward) {
            self.open(f, r, false, true, cx);
        }
    }

    fn open(&mut self, f: usize, r: usize, keep: bool, leave: bool, cx: &mut Context<Self>) {
        let place = self.list.open(f, r).clone();
        cx.emit(ReferencesEvent::Open { place, keep, leave });
        self.show_selected();
        cx.notify();
    }

    fn show_selected(&self) {
        let selected = self.list.selected();
        if let Some(at) = self.list.rows().iter().position(|r| Some(*r) == selected) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    fn dismiss(&mut self, row: Row, cx: &mut Context<Self>) {
        self.list.dismiss(row);
        if self.list.is_empty() {
            self.clear(cx);
        }
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let selected = self.list.selected();
        let collapsed = |f: usize| self.list.files()[f].collapsed;
        match (event.keystroke.key.as_str(), selected) {
            ("down", _) => self.list.select_beside(true),
            ("up", _) => self.list.select_beside(false),
            ("left", Some(Row::Reference(f, _))) => self.list.select(Row::File(f)),
            ("left", Some(Row::File(f))) if !collapsed(f) => self.list.toggle(f),
            ("right", Some(Row::File(f))) if collapsed(f) => self.list.toggle(f),
            ("enter", Some(Row::File(f))) => self.list.toggle(f),
            ("enter", Some(Row::Reference(f, r))) => self.open(f, r, false, true, cx),
            // The Delete key of a Mac keyboard is "backspace".
            ("delete" | "backspace", Some(row)) => self.dismiss(row, cx),
            _ => return,
        }
        self.show_selected();
        cx.stop_propagation();
        cx.notify();
    }

    fn title_actions(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        [
            ("references-refresh", "Refresh", Codicon::Refresh),
            ("references-clear", "Clear", Codicon::ClearAll),
            ("references-collapse", "Collapse All", Codicon::CollapseAll),
        ]
        .into_iter()
        .map(|(id, label, icon)| {
            if self.list.is_empty() {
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
                        _ => this.list.collapse_all(),
                    }
                    cx.notify();
                }))
                .test_support()
                .into_any_element()
        })
        .collect()
    }

    fn render_row(&self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.list.selected() == Some(row);
        let (Row::File(f) | Row::Reference(f, _)) = row;
        let file = &self.list.files()[f];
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
                            .text_size(size(theme::TEXT_SM))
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
                        this.list.toggle(f);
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

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let mono = cx.global::<Fonts>().mono.clone();
        let asked = self.history.first();
        let name = asked.map(|a| a.name.clone()).unwrap_or_default();
        let kind = match asked.map(|a| a.kind) {
            Some(AskedKind::Definitions) => "Definitions of",
            _ => "References to",
        };
        let (count, files) = (self.list.len(), self.list.files().len());
        let count = format!(
            "{} {} in {} {} for ",
            group(count),
            if count == 1 { "result" } else { "results" },
            group(files),
            if files == 1 { "file" } else { "files" },
        );
        let rows = self.list.rows();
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
                    .text_size(size(theme::TEXT_SM))
                    .line_height(size(theme::REFERENCES_LINE_HEIGHT))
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
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .child(name.clone()),
                            )
                            .test_support(),
                    )
                    .child(
                        div()
                            .flex()
                            .child(inert_link(
                                "references-open-in-editor",
                                "Open in editor",
                                theme::PRIMARY,
                            ))
                            .child("\u{a0}-\u{a0}")
                            .child(inert_link(
                                "references-send-to-agent",
                                "Send to agent",
                                theme::AGENT,
                            )),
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
                                rows[range]
                                    .iter()
                                    .map(|row| this.render_row(*row, cx))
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
                    .text_size(size(theme::TEXT_SM))
                    .line_height(size(theme::REFERENCES_LINE_HEIGHT))
                    .text_color(color(theme::MUTED))
                    .child("No results. Run an earlier search again:"),
            )
            .children(self.history.iter().enumerate().map(|(n, asked)| {
                let what = match asked.kind {
                    AskedKind::References => "references to",
                    AskedKind::Definitions => "definitions of",
                };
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
                            .text_size(size(theme::TEXT_REFERENCE_NAME))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(asked.name.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(size(theme::TEXT_SM))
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
            .child(sidebar::title_row("References", actions))
            .child(if self.list.is_empty() {
                self.render_history(cx)
            } else {
                self.render_list(cx)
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
            ReferencesEvent::Ask(asked) => self.ask_again(asked.clone(), window, cx),
            ReferencesEvent::Cleared => self
                .editors
                .update(cx, |editors, cx| editors.clear_matches(true, cx)),
        }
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
        if self.editors.read(cx).find(&asked.path).is_none() {
            let old = self.preview_tabs(self.groups.focused(), cx);
            let opened = self.editors.update(cx, |editors, cx| {
                editors.open_preview(&asked.path, &old, window, cx)
            });
            match opened {
                Ok(id) => self.select_doc(id, window, cx),
                Err(e) => {
                    crate::toast::show(crate::toast::Toast::error(e.to_string()), window, cx);
                    return;
                }
            }
            self.lsp_sync_docs(cx);
        }
        let offset = {
            let editors = self.editors.read(cx);
            let doc = editors.find(&asked.path).and_then(|id| editors.doc(id));
            let Some(doc) = doc else { return };
            let text = doc.state.read(cx).value();
            let offset = offset_of(&text, asked.line, asked.column);
            nearest_word(&text, offset, &asked.name).unwrap_or(offset)
        };
        self.lsp_ask(asked, offset, true, window, cx);
    }

    /// Whether F4 goes through the references: they were used last, or the
    /// search has nothing.
    pub(crate) fn steps_references(&self, cx: &gpui_kit::App) -> bool {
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
