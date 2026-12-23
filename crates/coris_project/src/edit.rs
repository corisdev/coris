//! What the editor's commands do to a text and its selections
//! (`specs/068-editor-commands`), without a window.
//!
//! A command takes the text and the selections, the active one first, and
//! returns the one [`Edit`] that does it: the editor makes that a single undo
//! step. Lines end with `\n`, as [`crate::doc`] hands the text out.

mod comments;
mod lines;
mod select;
mod typing;

use std::ops::Range;

pub use comments::{CommentForms, comment_forms, toggle_block_comment, toggle_line_comment};
pub use lines::{copy_lines, duplicate, move_lines};
pub use select::{expand, line_ends, matching_bracket, next_occurrence, occurrences, word_at};
pub use typing::{cut_lines, paste_line, surround};

/// A selection, or a cursor when `range` is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sel {
    /// Bytes in the text, on character boundaries.
    pub range: Range<usize>,
    /// The cursor is at the start.
    pub reversed: bool,
}

impl Sel {
    pub fn new(range: Range<usize>, reversed: bool) -> Self {
        let reversed = reversed && !range.is_empty();
        Self { range, reversed }
    }

    /// Where the cursor is.
    pub fn head(&self) -> usize {
        if self.reversed {
            self.range.start
        } else {
            self.range.end
        }
    }
}

/// One replacement, and the selections after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// The part of the text replaced: from the first change to the last.
    pub span: Range<usize>,
    pub text: String,
    /// In the new text, the active one first.
    pub selections: Vec<Sel>,
}

/// One small change of a command.
struct Change {
    at: Range<usize>,
    text: String,
    /// A cursor where the text goes in ends up after it.
    push: bool,
}

impl Change {
    fn insert(at: usize, text: impl Into<String>, push: bool) -> Self {
        Self {
            at: at..at,
            text: text.into(),
            push,
        }
    }

    fn delete(at: Range<usize>) -> Self {
        Self {
            at,
            text: String::new(),
            push: false,
        }
    }
}

/// Small changes in the order of the text, none overlapping.
struct Changes {
    list: Vec<Change>,
    /// How much the text grew before each change, and after the last.
    grown: Vec<isize>,
}

impl Changes {
    fn new(list: Vec<Change>) -> Self {
        debug_assert!(list.windows(2).all(|w| w[0].at.end <= w[1].at.start));
        let mut grown = vec![0];
        let mut total = 0;
        for change in &list {
            total += change.text.len() as isize - change.at.len() as isize;
            grown.push(total);
        }
        Self { list, grown }
    }

    /// Where `offset` is after the changes. `end` is for the end of a
    /// selection, which never takes in what is inserted there.
    fn map(&self, offset: usize, end: bool) -> usize {
        let mut ix = self.list.partition_point(|c| c.at.start < offset);
        if !end {
            let here = self.list[ix..].iter().take_while(|c| c.at.start == offset);
            if let Some(last) = here.enumerate().filter(|(_, c)| c.push).last() {
                ix += last.0 + 1;
            }
        }
        // Inside a removed part: to its start.
        let inside = ix
            .checked_sub(1)
            .map(|i| self.list[i].at.end.saturating_sub(offset))
            .unwrap_or(0);
        (offset + inside).saturating_add_signed(self.grown[ix])
    }

    fn map_sel(&self, sel: &Sel) -> Sel {
        let start = self.map(sel.range.start, false);
        let end = if sel.range.is_empty() {
            start
        } else {
            self.map(sel.range.end, true).max(start)
        };
        Sel::new(start..end, sel.reversed)
    }

    /// The changes as one replacement; `None` when nothing changes.
    fn into_edit(self, text: &str, selections: Vec<Sel>) -> Option<Edit> {
        let span = self.list.first()?.at.start..self.list.last()?.at.end;
        let mut out = String::new();
        let mut at = span.start;
        for change in &self.list {
            out.push_str(&text[at..change.at.start]);
            out.push_str(&change.text);
            at = change.at.end;
        }
        (out != text[span.clone()]).then(|| Edit {
            span,
            text: out,
            selections: merge(&selections),
        })
    }
}

/// The selections with those that meet made one: that overlap, or touch where
/// one of them is a cursor. The active one stays first, the others follow in
/// the order of the text.
fn merge(sels: &[Sel]) -> Vec<Sel> {
    let mut order: Vec<usize> = (0..sels.len()).collect();
    order.sort_by_key(|&i| (sels[i].range.start, sels[i].range.end));
    let mut out: Vec<(Sel, bool)> = Vec::with_capacity(sels.len());
    for i in order {
        let (sel, active) = (&sels[i], i == 0);
        if let Some((last, last_active)) = out.last_mut()
            && (sel.range.start < last.range.end
                || (sel.range.start == last.range.end
                    && (sel.range.is_empty() || last.range.is_empty())))
        {
            let reversed = if active || last.range.is_empty() {
                sel.reversed
            } else {
                last.reversed
            };
            let range = last.range.start..last.range.end.max(sel.range.end);
            *last = Sel::new(range, reversed);
            *last_active |= active;
        } else {
            out.push((sel.clone(), active));
        }
    }
    if let Some(at) = out.iter().position(|(_, active)| *active) {
        out[..=at].rotate_right(1);
    }
    out.into_iter().map(|(sel, _)| sel).collect()
}

fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |at| at + 1)
}

/// The end of the line, before its `\n`.
fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at)
}

/// The lines `sel` touches, without the last `\n`. The line a selection ends
/// at column 0 of is not touched.
fn touched(text: &str, sel: &Sel) -> Range<usize> {
    let start = line_start(text, sel.range.start);
    let mut last = sel.range.end;
    if !sel.range.is_empty() && text[..last].ends_with('\n') {
        last -= 1;
    }
    start..line_end(text, last)
}

/// The groups of lines the selections touch, in the order of the text, each
/// line in one group. With `adjacent`, groups on lines that follow each
/// other are one.
fn groups(text: &str, sels: &[Sel], adjacent: bool) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = sels.iter().map(|sel| touched(text, sel)).collect();
    all.sort_by_key(|g| (g.start, g.end));
    let mut out: Vec<Range<usize>> = Vec::with_capacity(all.len());
    for group in all {
        match out.last_mut() {
            Some(last) if group.start < last.end + 1 + usize::from(adjacent) => {
                last.end = last.end.max(group.end)
            }
            _ => out.push(group),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `text` with its selections marked: `|` is a cursor, `[..]` a
    /// selection, `<..]` one with the cursor at its start. The first one is
    /// the active one unless `*` stands before another.
    pub fn marked(text: &str) -> (String, Vec<Sel>) {
        let (mut out, mut sels) = (String::new(), Vec::new());
        let (mut open, mut active, mut next_active) = (None, 0, false);
        for c in text.chars() {
            match c {
                '*' => next_active = true,
                '|' | '[' | '<' => {
                    if next_active {
                        active = sels.len();
                        next_active = false;
                    }
                    if c == '|' {
                        sels.push(Sel::new(out.len()..out.len(), false));
                    } else {
                        open = Some((out.len(), c == '<'));
                    }
                }
                ']' => {
                    let (start, reversed) = open.take().unwrap();
                    sels.push(Sel::new(start..out.len(), reversed));
                }
                c => out.push(c),
            }
        }
        sels[..=active].rotate_right(1);
        (out, sels)
    }

    /// The text after `edit`, marked as [`marked`] reads it.
    pub fn applied(text: &str, edit: &Edit) -> String {
        let new = format!(
            "{}{}{}",
            &text[..edit.span.start],
            edit.text,
            &text[edit.span.end..]
        );
        show(&new, &edit.selections)
    }

    pub fn show(text: &str, sels: &[Sel]) -> String {
        let mut marks: Vec<(usize, usize, String)> = Vec::new();
        let first = sels.iter().map(|s| s.range.start).min();
        for (i, sel) in sels.iter().enumerate() {
            let star = if i == 0 && Some(sel.range.start) != first {
                "*"
            } else {
                ""
            };
            if sel.range.is_empty() {
                marks.push((sel.range.start, 1, format!("{star}|")));
            } else {
                let open = if sel.reversed { "<" } else { "[" };
                marks.push((sel.range.start, 2, format!("{star}{open}")));
                marks.push((sel.range.end, 0, "]".into()));
            }
        }
        marks.sort();
        let mut out = text.to_string();
        for (at, _, mark) in marks.iter().rev() {
            out.insert_str(*at, mark);
        }
        out
    }

    #[test]
    fn small_changes_become_one_and_carry_the_selections() {
        let (text, sels) = marked("é|a [b🦀c] d|");
        let b = text.find('b').unwrap();
        let changes = Changes::new(vec![
            Change::insert(2, "++", true),
            Change::insert(b, "<<", true),
            Change::delete(b + 1..b + 5),
            Change::insert(b + 6, ">>", false),
        ]);
        let sels = sels.iter().map(|s| changes.map_sel(s)).collect();
        let edit = changes.into_edit(&text, sels).unwrap();
        assert_eq!(edit.span, 2..b + 6);
        assert_eq!(edit.text, "++a <<bc>>");
        assert_eq!(edit.selections[0].range, 4..4);
        assert_eq!(edit.selections[1].range.len(), 2);
    }

    #[test]
    fn a_cursor_in_a_removed_part_goes_to_its_start() {
        let changes = Changes::new(vec![Change::delete(2..5)]);
        for (from, to) in [(1, 1), (2, 2), (3, 2), (5, 2), (6, 3)] {
            assert_eq!(changes.map(from, false), to, "{from}");
        }
    }

    #[test]
    fn changes_that_leave_the_text_are_none() {
        let same = Change {
            at: 0..1,
            text: "a".into(),
            push: false,
        };
        assert_eq!(Changes::new(vec![same]).into_edit("ab", vec![]), None);
        assert_eq!(Changes::new(vec![]).into_edit("ab", vec![]), None);
    }

    #[test]
    fn selections_that_meet_become_one_and_the_active_one_stays_first() {
        let sel = |range: Range<usize>| Sel::new(range, false);
        // Overlapping, and a cursor at an edge.
        assert_eq!(
            merge(&[sel(8..9), sel(0..3), sel(2..5), sel(5..5)]),
            [sel(8..9), sel(0..5)]
        );
        // Two that only touch stay two.
        assert_eq!(merge(&[sel(2..4), sel(0..2)]), [sel(2..4), sel(0..2)]);
        // The active one gives its direction.
        assert_eq!(
            merge(&[Sel::new(2..5, true), sel(0..3)]),
            [Sel::new(0..5, true)]
        );
    }
}
