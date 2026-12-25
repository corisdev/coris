//! Versions of one file side by side, scrolling as one: the panes of the
//! merge editor (`032` R6) and of Compare's three-way view (`066` R6). Every
//! pane is the editor's own text view, padded with blank rows so its lines
//! sit on the rows all panes share.

use std::cell::{Ref, RefCell};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use coris_git::{MergeLayout, Pane};
use coris_project::doc::language_for;
use gpui_kit::component::input::{
    EditorState, OverviewRulerDecoration, OverviewRulerDecorationCollection, Spacer, SpacerProvider,
};
use gpui_kit::{App, AppContext as _, Entity, Window};

use crate::theme::{self, color};

/// A pane's editor and its warning ticks.
pub(crate) struct PaneView {
    pub(crate) pane: Pane,
    pub(crate) state: Entity<EditorState>,
    ticks: Option<OverviewRulerDecorationCollection>,
    /// The offset this pane last reported, so a pane only leads the others
    /// when it moves itself.
    seen_y: f64,
}

impl PaneView {
    /// Moves the pane to `y` at once, so what it reports next is its real
    /// offset, not one that would pull the others back.
    fn follow(&mut self, y: f64, cx: &mut App) {
        self.seen_y = self.state.update(cx, |state, cx| {
            state.scroll_by_y_f64(y - state.scroll_y_f64(), cx);
            state.scroll_y_f64()
        });
    }
}

/// Pads a pane so its lines sit on the shared rows.
struct Padding {
    layout: Rc<RefCell<MergeLayout>>,
    pane: Pane,
}

impl SpacerProvider for Padding {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.layout
            .borrow()
            .padding(self.pane)
            .into_iter()
            .filter(|p| lines.contains(&p.line))
            .map(|p| {
                if p.above {
                    Spacer::above(p.line, p.rows)
                } else {
                    Spacer::below(p.line, p.rows)
                }
            })
            .collect()
    }
}

/// The byte ranges of runs of lines of `text`.
pub(crate) fn line_bytes<'a>(
    text: &str,
    lines: impl Iterator<Item = &'a Range<usize>>,
) -> Vec<Range<usize>> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .chain(std::iter::once(text.len()))
        .collect();
    let at = |line: usize| starts[line.min(starts.len() - 1)];
    lines.map(|l| at(l.start)..at(l.end)).collect()
}

/// The panes, the rows they share and the offset they are scrolled to. The
/// view that holds them observes each editor and calls [`Self::moved`].
#[derive(Default)]
pub(crate) struct SyncedPanes {
    views: Vec<PaneView>,
    layout: Rc<RefCell<MergeLayout>>,
    scroll_y: f64,
}

impl SyncedPanes {
    /// No panes yet, scrolled to `scroll_y` once they are there.
    pub(crate) fn at(scroll_y: f64) -> Self {
        Self {
            scroll_y,
            ..Self::default()
        }
    }

    /// Adds a pane with `text`, at the others' offset; only the Result can
    /// be typed in.
    pub(crate) fn add(
        &mut self,
        pane: Pane,
        text: &str,
        path: &Path,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<EditorState> {
        let provider = Rc::new(Padding {
            layout: self.layout.clone(),
            pane,
        });
        let (text, language) = (text.to_owned(), language_for(path));
        let state = cx.new(|cx| {
            // Folding a single pane would break the shared rows; only
            // Collapse Unchanged Regions folds, in every pane.
            let mut state = EditorState::new(window, cx)
                .folding(false)
                // The panes scroll as one; a stretch past the end would
                // move only the one under the pointer.
                .scroll_bounce(false)
                .language(language)
                .soft_wrap(false)
                .default_value(text);
            state.set_readonly(pane != Pane::Result, cx);
            state.set_spacer_provider(Some(provider), cx);
            state
        });
        if self.scroll_y != 0. {
            let y = self.scroll_y;
            state.update(cx, |state, cx| state.set_scroll_y_f64(y, cx));
        }
        self.views.push(PaneView {
            pane,
            state: state.clone(),
            ticks: None,
            seen_y: 0.,
        });
        state
    }

    pub(crate) fn remove(&mut self, pane: Pane) {
        self.views.retain(|p| p.pane != pane);
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, PaneView> {
        self.views.iter()
    }

    pub(crate) fn state(&self, pane: Pane) -> Option<&Entity<EditorState>> {
        self.iter().find(|p| p.pane == pane).map(|p| &p.state)
    }

    pub(crate) fn layout(&self) -> Ref<'_, MergeLayout> {
        self.layout.borrow()
    }

    /// The rows as the panes read them, for what is drawn over them.
    pub(crate) fn shared_layout(&self) -> Rc<RefCell<MergeLayout>> {
        self.layout.clone()
    }

    /// New shared rows; [`Self::refresh`] shows them.
    pub(crate) fn set_layout(&mut self, layout: MergeLayout) {
        *self.layout.borrow_mut() = layout;
    }

    /// Pads the panes again, with warning ticks at the byte ranges `ticks`
    /// gives for each.
    pub(crate) fn refresh(&mut self, ticks: impl Fn(Pane) -> Vec<Range<usize>>, cx: &mut App) {
        for view in &mut self.views {
            let ranges = ticks(view.pane);
            if let Some(ticks) = view.ticks.take() {
                ticks.dispose(cx);
            }
            view.ticks = Some(view.state.update(cx, |state, cx| {
                state.refresh_spacers(cx);
                state.create_overview_ruler_decorations_collection(
                    ranges
                        .into_iter()
                        .map(|r| {
                            OverviewRulerDecoration::new(r).with_color(color(theme::WARNING).into())
                        })
                        .collect(),
                    cx,
                )
            }));
        }
    }

    /// The offset every pane shares.
    pub(crate) fn scroll_y(&self) -> f64 {
        self.scroll_y
    }

    /// Scrolls every pane to `y`.
    pub(crate) fn scroll_to(&mut self, y: f64, cx: &mut App) {
        self.scroll_y = y;
        for view in &mut self.views {
            view.follow(y, cx);
            // Again once laid out: folding may have changed the height.
            view.state
                .update(cx, |state, cx| state.set_scroll_y_f64(y, cx));
        }
    }

    /// A pane scrolled or changed: the others follow its offset. Whether
    /// they moved.
    pub(crate) fn moved(&mut self, state: &Entity<EditorState>, cx: &mut App) -> bool {
        let y = state.read(cx).scroll_y_f64();
        let Some(view) = self.views.iter_mut().find(|p| p.state == *state) else {
            return false;
        };
        // Only a change of the pane's own offset leads: a pane given a
        // deferred offset reads its old one until it lays out.
        if (y - view.seen_y).abs() < 0.5 {
            return false;
        }
        view.seen_y = y;
        // A deferred offset landing: the pane caught up with the others.
        if (y - self.scroll_y).abs() < 0.5 {
            return false;
        }
        self.scroll_y = y;
        for view in &mut self.views {
            if view.state != *state {
                view.follow(y, cx);
            }
        }
        true
    }
}
