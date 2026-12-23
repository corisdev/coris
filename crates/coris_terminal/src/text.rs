//! The text of the grid as the program printed it: rows the terminal wrapped
//! are one line (`specs/071-terminal-links-find-split`, research R1).

use std::ops::Range;

use alacritty_terminal::Term;
use alacritty_terminal::event::{EventListener, VoidListener};
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::Config;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::Processor;

use crate::GridSize;

/// How many rows a line is followed past the place it is looked at.
pub(crate) const MAX_ROWS: i32 = 1000;

/// Cells of one row, counted as in [`crate::Point`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub row: i32,
    pub cols: Range<u16>,
}

impl Span {
    pub fn contains(&self, at: crate::Point) -> bool {
        self.row == at.row && self.cols.contains(&at.col)
    }
}

/// A line as it was printed, trailing blanks removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Printed {
    pub text: String,
    pub first: Line,
    pub last: Line,
}

/// One character of a line: its cells and its bytes in [`Printed::text`].
struct Placed {
    line: Line,
    cols: Range<usize>,
    bytes: Range<usize>,
}

fn wraps(grid: &Grid<Cell>, line: Line) -> bool {
    grid[line][grid.last_column()]
        .flags
        .contains(Flags::WRAPLINE)
}

/// The line that starts at `first`, not followed past `end`.
fn read(grid: &Grid<Cell>, first: Line, end: Line) -> Printed {
    let mut last = first;
    while last < end && wraps(grid, last) {
        last += 1;
    }
    let mut text = String::with_capacity(grid.columns());
    let mut line = first;
    while line <= last {
        let row = &grid[line];
        for col in 0..grid.columns() {
            push(&row[Column(col)], &mut text);
        }
        line += 1;
    }
    text.truncate(text.trim_end().len());
    Printed { text, first, last }
}

/// Adds what `cell` shows; false for the spare cell of a wide character.
fn push(cell: &Cell, text: &mut String) -> bool {
    if cell
        .flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
    {
        return false;
    }
    if cell.flags.contains(Flags::HIDDEN) {
        text.push(' ');
    } else {
        text.push(cell.c);
        text.extend(cell.zerowidth().into_iter().flatten());
    }
    true
}

/// The line that covers row `at`.
pub(crate) fn line_at(grid: &Grid<Cell>, at: Line) -> Printed {
    let mut first = at;
    let top = grid.topmost_line().max(at - MAX_ROWS);
    while first > top && wraps(grid, first - 1i32) {
        first -= 1;
    }
    read(grid, first, grid.bottommost_line().min(at + MAX_ROWS))
}

/// The lines that cover the rows `from..=to`.
pub(crate) fn lines_in(grid: &Grid<Cell>, from: Line, to: Line) -> Vec<Printed> {
    let mut lines = vec![line_at(grid, from)];
    while let Some(last) = lines.last().map(|l| l.last).filter(|l| *l < to) {
        let end = grid.bottommost_line().min(last + 1 + MAX_ROWS);
        lines.push(read(grid, last + 1, end));
    }
    lines
}

/// Every line, history and screen.
pub(crate) fn all_lines(grid: &Grid<Cell>) -> Vec<Printed> {
    let mut lines = Vec::with_capacity(grid.total_lines());
    let mut first = grid.topmost_line();
    while first <= grid.bottommost_line() {
        let line = read(grid, first, grid.bottommost_line());
        first = line.last + 1;
        lines.push(line);
    }
    lines
}

/// Sends output that did not come through a PTY: its lines may end with a
/// line feed alone.
pub(crate) fn print<T: EventListener>(parser: &mut Processor, term: &mut Term<T>, bytes: &[u8]) {
    for line in bytes.split_inclusive(|b| *b == b'\n') {
        parser.advance(term, line);
        if line.ends_with(b"\n") {
            parser.advance(term, b"\r");
        }
    }
}

/// Bytes read for [`plain_tail`]: enough for a few long lines.
const TAIL_BYTES: usize = 8 * 1024;

/// The last `n` lines that are not blank, as plain text: the end of a
/// program's output as a terminal would show it, so colors go and a progress
/// line reads as its last state (`073` R9).
pub fn plain_tail(bytes: &[u8], n: usize) -> Vec<String> {
    let cut = bytes.len().saturating_sub(TAIL_BYTES);
    let mut tail = &bytes[cut..];
    if cut > 0 {
        // Not from inside a character or an escape sequence.
        let starts = |set: &[u8]| tail.iter().position(|b| set.contains(b));
        let at = starts(b"\n").or_else(|| starts(b"\r\x1b "));
        tail = &tail[at.unwrap_or(0)..];
    }
    // All of it on the screen: a history, however short, takes 1,000 rows at
    // once, about 5 MB for each drawing of a card.
    let config = Config {
        scrolling_history: 0,
        ..Config::default()
    };
    let grid = GridSize {
        rows: TAIL_BYTES / 200 + 8,
        cols: 200,
    };
    let mut term = Term::new(config, &grid, VoidListener);
    let mut parser: Processor = Processor::new();
    print(&mut parser, &mut term, tail);
    let mut lines: Vec<String> = all_lines(term.grid())
        .into_iter()
        .rev()
        .map(|line| line.text)
        .filter(|text| !text.is_empty())
        .take(n)
        .collect();
    lines.reverse();
    lines
}

fn placed<'a>(grid: &'a Grid<Cell>, line: &'a Printed) -> impl Iterator<Item = Placed> + 'a {
    let rows = line.first.0..=line.last.0;
    let mut end = 0;
    rows.flat_map(move |row| (0..grid.columns()).map(move |col| (Line(row), col)))
        .filter_map(move |(at, col)| {
            let cell = &grid[at][Column(col)];
            let mut text = String::new();
            if !push(cell, &mut text) {
                return None;
            }
            let start = end;
            end += text.len();
            let width = if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            };
            Some(Placed {
                line: at,
                cols: col..col + width,
                bytes: start..end,
            })
        })
}

/// The character of `line` at a cell; `None` past its text.
pub(crate) fn byte_at(
    grid: &Grid<Cell>,
    line: &Printed,
    at: Line,
    col: usize,
) -> Option<Range<usize>> {
    placed(grid, line)
        .find(|p| p.line == at && p.cols.contains(&col))
        .map(|p| p.bytes)
        .filter(|b| b.end <= line.text.len())
}

/// The cells of `bytes`, one span a row; rows count from `Line(0)`.
pub(crate) fn spans(grid: &Grid<Cell>, line: &Printed, bytes: &Range<usize>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let hit = placed(grid, line)
        .skip_while(|p| p.bytes.end <= bytes.start)
        .take_while(|p| p.bytes.start < bytes.end);
    for p in hit {
        let cols = p.cols.start as u16..p.cols.end as u16;
        match out.last_mut().filter(|s| s.row == p.line.0) {
            Some(span) => span.cols.end = cols.end,
            None => out.push(Span {
                row: p.line.0,
                cols,
            }),
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use alacritty_terminal::Term;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Scroll;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::GridSize;

    /// An emulator of `rows` x `cols` that was sent `bytes`.
    pub(crate) fn term(rows: usize, cols: usize, bytes: &str) -> Term<VoidListener> {
        let config = Config {
            scrolling_history: crate::SCROLLBACK_LINES,
            ..Config::default()
        };
        let mut term = Term::new(config, &GridSize { rows, cols }, VoidListener);
        feed(&mut term, bytes);
        term
    }

    pub(crate) fn feed(term: &mut Term<VoidListener>, bytes: &str) {
        let mut parser: Processor = Processor::new();
        parser.advance(term, bytes.as_bytes());
    }

    fn texts(lines: &[Printed]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn wrapped_rows_are_one_line() {
        let t = term(5, 4, "abcdefghij\r\nxy  \r\n");
        let grid = t.grid();
        let line = line_at(grid, Line(1));
        assert_eq!(line.text, "abcdefghij");
        assert_eq!((line.first, line.last), (Line(0), Line(2)));
        assert_eq!(texts(&all_lines(grid)), ["abcdefghij", "xy", ""]);
        let span = |row, cols| Span { row, cols };
        assert_eq!(
            spans(grid, &line, &(2..9)),
            [span(0, 2..4), span(1, 0..4), span(2, 0..1)]
        );
        assert_eq!(byte_at(grid, &line, Line(1), 1), Some(5..6));
        assert_eq!(byte_at(grid, &line, Line(2), 2), None, "past the text");
    }

    #[test]
    fn wide_characters_and_marks_keep_their_cells() {
        // The second wide character does not fit in the row: a spare cell.
        let t = term(4, 5, "\u{4f60}ab\u{597d}e\u{301}x");
        let line = line_at(t.grid(), Line(0));
        assert_eq!(line.text, "\u{4f60}ab\u{597d}e\u{301}x");
        assert_eq!(byte_at(t.grid(), &line, Line(0), 1), Some(0..3));
        let good = line.text.find('\u{597d}').unwrap();
        assert_eq!(
            spans(t.grid(), &line, &(good..good + 6)),
            [Span { row: 1, cols: 0..3 }]
        );
    }

    #[test]
    fn lines_in_view_follow_the_scrolling() {
        let mut t = term(3, 4, "abcdefgh\r\n1\r\n2\r\n3\r\n4");
        t.scroll_display(Scroll::Top);
        let top = Line(-(t.grid().display_offset() as i32));
        let bottom = top + 2;
        // The view starts in the middle of a wrapped line when scrolled by one.
        assert_eq!(
            texts(&lines_in(t.grid(), top + 1, bottom)),
            ["abcdefgh", "1"]
        );
    }

    #[test]
    fn a_full_screen_program_has_its_own_lines() {
        let t = term(3, 10, "shell\r\n\x1b[?1049h\x1b[Hvim");
        assert_eq!(texts(&all_lines(t.grid())), ["vim", "", ""]);
    }

    #[test]
    fn a_line_without_an_end_is_followed_a_limited_way() {
        let t = term(5, 10, &"x".repeat(10 * 3000));
        let line = line_at(t.grid(), Line(-1500));
        assert_eq!(line.last.0 - line.first.0, 2 * MAX_ROWS);
    }

    #[test]
    fn a_tail_is_what_the_terminal_shows() {
        let tail = |text: &str, n| plain_tail(text.as_bytes(), n);
        assert_eq!(
            tail("\x1b[32mok\x1b[0m one\r\n\x1b[1;31mtwo\x1b[0m", 5),
            ["ok one", "two"]
        );
        // Line feeds alone, and blank lines at the end and between.
        assert_eq!(tail("a\nb\n\nc\n  \n\n", 2), ["b", "c"]);
        // A progress line that is written again and again.
        assert_eq!(tail("start\n 10%\r 50%\r100%", 2), ["start", "100%"]);
        assert_eq!(tail("long text\r\x1b[Kdone", 1), ["done"]);
        assert_eq!(tail("日本 e\u{301}!\n", 1), ["日本 e\u{301}!"]);
        assert!(tail("", 3).is_empty() && tail("a", 0).is_empty());
    }

    #[test]
    fn a_long_line_is_one_line() {
        let long = "x".repeat(450);
        assert_eq!(plain_tail(long.as_bytes(), 2), [long]);
        // Also the longest that is read.
        let long = "x".repeat(TAIL_BYTES);
        assert_eq!(plain_tail(long.as_bytes(), 2), [long]);
    }

    #[test]
    fn a_tail_cut_from_long_output_starts_clean() {
        // Cut in a line: that line goes.
        let mut text = "é\x1b[31m".repeat(TAIL_BYTES);
        text.push_str("\x1b[0m\nlast\n");
        assert_eq!(plain_tail(text.as_bytes(), 3), ["last"]);
        // Nothing but one line, cut at every place of its parts.
        for shift in 0..8 {
            let text = format!("{}{}", "é\x1b[31m".repeat(TAIL_BYTES), "z".repeat(shift));
            let shown = plain_tail(text.as_bytes(), 1).remove(0);
            assert!(
                shown.trim_end_matches('z').chars().all(|c| c == 'é'),
                "{shift}: {shown}"
            );
        }
        // The end is inside a character and inside a sequence.
        assert_eq!(plain_tail(&"abé".as_bytes()[..3], 1), ["ab"]);
        assert_eq!(plain_tail(b"ab\x1b[3", 1), ["ab"]);
    }
}
