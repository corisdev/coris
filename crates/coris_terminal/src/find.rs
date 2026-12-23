//! Finding text in a terminal (`specs/071-terminal-links-find-split`, R6, R7).
//! The current match is the terminal's selection: the emulator moves it with
//! the output.

use std::ops::Range;
use std::sync::Arc;

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;

use crate::process::Listener;
use crate::text::{self, Printed, Span};

/// Byte ranges of the matches in one printed line, in order, none empty.
pub type Matches<'a> = &'a dyn Fn(&str) -> Vec<Range<usize>>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Found {
    pub total: usize,
    /// The number of the match that is selected, from 1, top to bottom.
    pub current: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The match nearest the bottom.
    Bottom,
    Above,
    Below,
}

/// Searches one terminal, from any thread.
#[derive(Clone)]
pub struct Finder {
    pub(crate) term: Arc<FairMutex<Term<Listener>>>,
}

impl Finder {
    /// Copies the text, then counts with the terminal free to go on.
    pub fn count(&self, find: Matches<'_>) -> Found {
        let (lines, selected) = {
            let term = self.term.lock();
            let lines = text::all_lines(term.grid());
            let selected = selected(&term, &lines);
            (lines, selected)
        };
        count(&lines, selected, find)
    }

    /// Selects a match and brings it into view: from the selection, else
    /// from match number `from`, wrapping. False when there is none.
    pub fn step(&self, find: Matches<'_>, step: Step, from: Option<usize>) -> bool {
        self::step(&mut self.term.lock(), find, step, from)
    }
}

/// The selection as line number and bytes, when it lies in one line. The end
/// is the start's when it does not.
fn selected<T: EventListener>(term: &Term<T>, lines: &[Printed]) -> Option<(usize, Range<usize>)> {
    let range = term.selection.as_ref()?.to_range(term)?;
    let ix = lines.partition_point(|l| l.last < range.start.line);
    let line = lines.get(ix)?;
    let byte = |p: GridPoint| text::byte_at(term.grid(), line, p.line, p.column.0);
    let start = byte(range.start).map_or(line.text.len(), |b| b.start);
    let end = byte(range.end).map_or(start, |b| b.end);
    Some((ix, start..end))
}

fn count(lines: &[Printed], selected: Option<(usize, Range<usize>)>, find: Matches<'_>) -> Found {
    let mut found = Found::default();
    for (ix, line) in lines.iter().enumerate() {
        let ranges = find(&line.text);
        if let Some((at, range)) = &selected
            && *at == ix
            && let Some(n) = ranges.iter().position(|r| r == range)
        {
            found.current = Some(found.total + n + 1);
        }
        found.total += ranges.len();
    }
    found
}

fn step<T: EventListener>(
    term: &mut Term<T>,
    find: Matches<'_>,
    step: Step,
    from: Option<usize>,
) -> bool {
    let lines = text::all_lines(term.grid());
    let start = selected(term, &lines)
        .map(|(ix, range)| (ix, range.start))
        .or_else(|| nth(&lines, find, from?));
    let Some((ix, range)) = pick(&lines, find, step, start) else {
        return false;
    };
    let spans = text::spans(term.grid(), &lines[ix], &range);
    let (Some(first), Some(last)) = (spans.first(), spans.last()) else {
        return false;
    };
    let from = GridPoint::new(Line(first.row), Column(usize::from(first.cols.start)));
    let to = GridPoint::new(Line(last.row), Column(usize::from(last.cols.end) - 1));
    let mut selection = Selection::new(SelectionType::Simple, from, Side::Left);
    selection.update(to, Side::Right);
    term.selection = Some(selection);
    // In the middle of the view when it is not in view yet.
    let (offset, rows) = (
        term.grid().display_offset() as i32,
        term.screen_lines() as i32,
    );
    if from.line.0 + offset < 0 || to.line.0 + offset >= rows {
        term.scroll_display(Scroll::Delta(rows / 2 - from.line.0 - offset));
    }
    true
}

/// The line and first byte of match number `n`, or of the last.
fn nth(lines: &[Printed], find: Matches<'_>, n: usize) -> Option<(usize, usize)> {
    let mut left = n.max(1);
    let mut last = None;
    for (ix, line) in lines.iter().enumerate() {
        for range in find(&line.text) {
            last = Some((ix, range.start));
            left -= 1;
            if left == 0 {
                return last;
            }
        }
    }
    last
}

/// The match one `step` from `start`.
fn pick(
    lines: &[Printed],
    find: Matches<'_>,
    step: Step,
    start: Option<(usize, usize)>,
) -> Option<(usize, Range<usize>)> {
    let in_line = |ix: usize| find(&lines[ix].text).into_iter().map(move |r| (ix, r));
    let n = lines.len();
    match (step, start) {
        (Step::Below, Some((at, byte))) => in_line(at)
            .find(|(_, r)| r.start > byte)
            .or_else(|| (at + 1..n).chain(0..=at).find_map(|ix| in_line(ix).next())),
        (Step::Below, None) => (0..n).find_map(|ix| in_line(ix).next()),
        (Step::Above, Some((at, byte))) => {
            in_line(at).rfind(|(_, r)| r.start < byte).or_else(|| {
                let above = (0..at).rev().chain((at..n).rev());
                above.into_iter().find_map(|ix| in_line(ix).next_back())
            })
        }
        (Step::Bottom, _) | (Step::Above, None) => {
            (0..n).rev().find_map(|ix| in_line(ix).next_back())
        }
    }
}

/// The matches in the rows of the view, in the view's rows.
pub(crate) fn in_view<T: EventListener>(term: &Term<T>, find: Matches<'_>) -> Vec<Span> {
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let rows = 0..grid.screen_lines() as i32;
    let lines = text::lines_in(grid, Line(-offset), Line(rows.end - 1 - offset));
    let mut out = Vec::new();
    for line in &lines {
        for range in find(&line.text) {
            out.extend(text::spans(grid, line, &range).into_iter().filter_map(|s| {
                let row = s.row + offset;
                rows.contains(&row).then_some(Span { row, ..s })
            }));
        }
    }
    out
}

/// Where the selection starts, for [`hold`].
pub(crate) fn anchor<T: EventListener>(term: &Term<T>) -> Option<(i32, usize)> {
    if term.grid().display_offset() > 0 {
        // The emulator keeps a view that is scrolled back.
        return None;
    }
    let line = term.selection.as_ref()?.to_range(term)?.start.line.0;
    Some((line, term.history_size()))
}

/// Scrolls the view back by as much as output moved the text since
/// [`anchor`], so the view stands still (R7).
pub(crate) fn hold<T: EventListener>(term: &mut Term<T>, before: Option<(i32, usize)>) {
    let Some((line, history)) = before else {
        return;
    };
    let Some((now, grown)) = anchor(term) else {
        return;
    };
    // Lines moved inside a part of the screen do not enter the history.
    let into_history = if grown < crate::SCROLLBACK_LINES {
        grown.saturating_sub(history) as i32
    } else {
        i32::MAX
    };
    let moved = (line - now).min(into_history);
    if moved > 0 {
        term.scroll_display(Scroll::Delta(moved));
    }
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;

    use super::*;
    use crate::GridSize;
    use crate::text::tests::{feed, term};

    type T = Term<VoidListener>;

    fn word(needle: &'static str) -> impl Fn(&str) -> Vec<Range<usize>> {
        move |line| {
            line.match_indices(needle)
                .map(|(at, s)| at..at + s.len())
                .collect()
        }
    }

    fn found(t: &T, needle: &'static str) -> Found {
        let lines = text::all_lines(t.grid());
        count(&lines, selected(t, &lines), &word(needle))
    }

    fn go(t: &mut T, needle: &'static str, s: Step) -> Option<usize> {
        assert!(step(t, &word(needle), s, None));
        let found = found(t, needle);
        assert_eq!(t.selection_to_string().as_deref(), Some(needle));
        found.current
    }

    fn top_row(t: &T) -> String {
        let line = Line(-(t.grid().display_offset() as i32));
        (0..t.columns())
            .map(|c| t.grid()[line][Column(c)].c)
            .collect::<String>()
            .trim_end()
            .into()
    }

    #[test]
    fn steps_go_through_all_matches_and_wrap() {
        let mut t = term(3, 20, "one x\r\nx two x\r\nthree\r\nfour x\r\nfive");
        assert_eq!(found(&t, "x").total, 4);
        assert_eq!(go(&mut t, "x", Step::Bottom), Some(4));
        assert_eq!(go(&mut t, "x", Step::Above), Some(3));
        assert_eq!(go(&mut t, "x", Step::Above), Some(2));
        assert_eq!(go(&mut t, "x", Step::Above), Some(1));
        assert_eq!(go(&mut t, "x", Step::Above), Some(4));
        assert_eq!(go(&mut t, "x", Step::Below), Some(1));
        assert_eq!(go(&mut t, "x", Step::Below), Some(2));
        assert!(!step(&mut t, &word("none"), Step::Above, None));
    }

    #[test]
    fn a_single_match_is_its_own_neighbour() {
        let mut t = term(3, 20, "a x b");
        for s in [Step::Bottom, Step::Above, Step::Below] {
            assert_eq!(go(&mut t, "x", s), Some(1));
        }
    }

    #[test]
    fn a_match_over_two_rows_is_one() {
        let mut t = term(4, 5, "abcneedle z");
        assert_eq!(go(&mut t, "needle", Step::Bottom), Some(1));
        let span = |row, cols| Span { row, cols };
        assert_eq!(in_view(&t, &word("needle")), [span(0, 3..5), span(1, 0..4)]);
    }

    #[test]
    fn a_match_out_of_view_comes_into_view() {
        let lines: String = (0..200).map(|n| format!("line {n}\r\n")).collect();
        let mut t = term(10, 20, &lines);
        assert_eq!(go(&mut t, "line 50", Step::Bottom), Some(1));
        assert_eq!(in_view(&t, &word("line 50"))[0].row, 5);
        assert_eq!(go(&mut t, "line 199", Step::Bottom), Some(1));
        assert_eq!(in_view(&t, &word("line 199")).len(), 1);
    }

    #[test]
    fn without_a_selection_a_step_starts_from_the_number() {
        let mut t = term(5, 20, "x\r\nx\r\nx\r\nx");
        assert!(step(&mut t, &word("x"), Step::Above, Some(3)));
        assert_eq!(found(&t, "x").current, Some(2));
        t.selection = None;
        assert_eq!(found(&t, "x").current, None);
        assert!(step(&mut t, &word("x"), Step::Below, Some(99)));
        assert_eq!(
            found(&t, "x").current,
            Some(1),
            "held to the last, then wraps"
        );
    }

    #[test]
    fn the_users_selection_is_the_start() {
        let mut t = term(5, 20, "x\r\nhere\r\nx");
        let mut s = Selection::new(
            SelectionType::Simple,
            GridPoint::new(Line(1), Column(1)),
            Side::Left,
        );
        s.update(GridPoint::new(Line(1), Column(2)), Side::Right);
        t.selection = Some(s);
        assert_eq!(
            found(&t, "x"),
            Found {
                total: 2,
                current: None
            }
        );
        assert_eq!(go(&mut t, "x", Step::Above), Some(1));
    }

    #[test]
    fn every_match_counts_and_a_new_width_keeps_the_count() {
        let mut t = term(5, 40, &"xx xx xx\r\n".repeat(5000));
        assert_eq!(found(&t, "x").total, 30_000);
        go(&mut t, "x", Step::Bottom);
        t.resize(GridSize { rows: 5, cols: 7 });
        assert_eq!(found(&t, "x").current, None);
        // Fewer lines fit the history when each takes two rows.
        assert!(found(&t, "xx").total > 10_000);
        t.grid_mut().clear_history();
        // Four rows of the screen, seven cells each, at most.
        assert!(found(&t, "x").total <= 4 * 7);
    }

    #[test]
    fn a_full_screen_program_is_searched_alone() {
        let t = term(3, 10, "x\r\nx\r\n\x1b[?1049h\x1b[Hx");
        assert_eq!(found(&t, "x").total, 1);
    }

    #[test]
    fn output_moves_neither_the_match_nor_the_held_view() {
        for before in [3, 30, 12_000] {
            let lines: String = (0..before).map(|n| format!("line {n}\r\n")).collect();
            let mut t = term(10, 20, &lines);
            let number = go(&mut t, "line", Step::Bottom);
            let top = top_row(&t);
            for _ in 0..40 {
                let at = anchor(&t);
                feed(&mut t, "new\r\nnew\r\nnew\r\n");
                hold(&mut t, at);
            }
            assert_eq!(top_row(&t), top, "after {before} lines");
            let now = found(&t, "line");
            assert_eq!(now.current, Some(now.total), "{number:?}");
            t.scroll_display(Scroll::Bottom);
            assert_eq!(top_row(&t), "new");
        }
    }

    #[test]
    fn lines_moved_inside_the_screen_do_not_scroll_the_view() {
        let mut t = term(6, 20, "a\r\nb\r\nc\r\nx\r\nd");
        go(&mut t, "x", Step::Bottom);
        let at = anchor(&t);
        // A region below the first row scrolls up by one.
        feed(&mut t, "\x1b[2;6r\x1b[S");
        hold(&mut t, at);
        assert_eq!(t.grid().display_offset(), 0);
    }
}
