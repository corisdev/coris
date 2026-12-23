//! Move Line, Copy Line and Duplicate Selection.

use std::ops::Range;

use super::{Change, Changes, Edit, Sel, groups, line_end, line_start, merge, touched};

/// Moves the lines the selections touch over the line below or above. Lines
/// at the end of the file stay while the others move.
pub fn move_lines(text: &str, sels: &[Sel], down: bool) -> Option<Edit> {
    let mut changes = Vec::new();
    // Each group that moves, and how far.
    let mut moved: Vec<(Range<usize>, isize)> = Vec::new();
    for group in groups(text, sels, true) {
        let lines = &text[group.clone()];
        if down && group.end < text.len() {
            let end = line_end(text, group.end + 1);
            let next = &text[group.end + 1..end];
            moved.push((group.clone(), next.len() as isize + 1));
            changes.push(Change {
                at: group.start..end,
                text: format!("{next}\n{lines}"),
                push: false,
            });
        } else if !down && group.start > 0 {
            let start = line_start(text, group.start - 1);
            let above = &text[start..group.start - 1];
            moved.push((group.clone(), -(above.len() as isize) - 1));
            changes.push(Change {
                at: start..group.end,
                text: format!("{lines}\n{above}"),
                push: false,
            });
        }
    }
    let sels = sels
        .iter()
        .map(|sel| {
            let at = moved.partition_point(|(group, _)| group.end < sel.range.start);
            let by = match moved.get(at) {
                Some((group, by)) if group.start <= sel.range.start => *by,
                _ => 0,
            };
            // A selection that ends at column 0 of the next line may have no
            // next line to end on.
            let to = |offset: usize| offset.saturating_add_signed(by).min(text.len());
            Sel::new(to(sel.range.start)..to(sel.range.end), sel.reversed)
        })
        .collect();
    Changes::new(changes).into_edit(text, sels)
}

/// Copies the lines the selections touch beside themselves. The selections
/// are on the lower copy after `down`, else on the upper one.
pub fn copy_lines(text: &str, sels: &[Sel], down: bool) -> Option<Edit> {
    let changes = groups(text, sels, false)
        .into_iter()
        .map(|group| Change::insert(group.start, format!("{}\n", &text[group]), down))
        .collect();
    let changes = Changes::new(changes);
    let sels = sels
        .iter()
        .map(|sel| {
            // Both ends are on the copy the start is on.
            let start = line_start(text, sel.range.start);
            let by = changes.map(start, false) - start;
            Sel::new(sel.range.start + by..sel.range.end + by, sel.reversed)
        })
        .collect();
    changes.into_edit(text, sels)
}

/// Inserts a copy of each selection after it and selects the copy; a cursor
/// copies its line down.
pub fn duplicate(text: &str, sels: &[Sel]) -> Option<Edit> {
    let sels = merge(sels);
    let (cursors, selected): (Vec<Sel>, Vec<Sel>) =
        sels.iter().cloned().partition(|s| s.range.is_empty());
    // A line a selection touches is not copied for a cursor as well.
    let taken = groups(text, &selected, false);
    let copies_line = |cursor: &Sel| {
        let at = cursor.range.start;
        let next = taken.partition_point(|t| t.end < at);
        taken.get(next).is_none_or(|t| at < t.start)
    };
    let lines: Vec<Sel> = cursors.into_iter().filter(|c| copies_line(c)).collect();
    let mut changes: Vec<Change> = selected
        .iter()
        .map(|s| Change::insert(s.range.end, &text[s.range.clone()], false))
        .collect();
    changes.extend(
        groups(text, &lines, false)
            .into_iter()
            .map(|group| Change::insert(group.start, format!("{}\n", &text[group]), true)),
    );
    // The copy of a selection that ends where a copied line starts is first.
    changes.sort_by_key(|c| (c.at.start, c.push));
    let changes = Changes::new(changes);
    let sels = sels
        .iter()
        .map(|sel| {
            if sel.range.is_empty() {
                let start = touched(text, sel).start;
                let by = changes.map(start, false) - start;
                // Copies made on this line before the cursor.
                let at = if copies_line(sel) {
                    sel.range.start + by
                } else {
                    changes.map(sel.range.start, true)
                };
                Sel::new(at..at, false)
            } else {
                let at = changes.map(sel.range.end, true);
                Sel::new(at..at + sel.range.len(), sel.reversed)
            }
        })
        .collect();
    changes.into_edit(text, sels)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{applied, marked};
    use super::*;

    fn run(text: &str, command: impl Fn(&str, &[Sel]) -> Option<Edit>) -> String {
        let (text, sels) = marked(text);
        match command(&text, &sels) {
            Some(edit) => applied(&text, &edit),
            None => "none".into(),
        }
    }

    fn down(text: &str) -> String {
        run(text, |t, s| move_lines(t, s, true))
    }

    fn up(text: &str) -> String {
        run(text, |t, s| move_lines(t, s, false))
    }

    #[test]
    fn lines_change_places_with_the_one_beside_them() {
        assert_eq!(down("a|\nb\nc\n"), "b\na|\nc\n");
        assert_eq!(up("a\nb\n[c\nd]\ne"), "a\n[c\nd]\nb\ne");
        assert_eq!(down("a\n<é🦀\nb]\nc\n"), "a\nc\n<é🦀\nb]\n");
        // Up to column 0 of the next line: that line does not move along.
        assert_eq!(down("[a\n]b\nc"), "b\n[a\n]c");
        assert_eq!(up("a\n[b\n]c"), "[b\n]a\nc");
    }

    #[test]
    fn the_first_and_the_last_line_stay() {
        assert_eq!(up("a|\nb"), "none");
        assert_eq!(down("a\nb|"), "none");
        assert_eq!(up("|"), "none");
    }

    #[test]
    fn a_last_line_without_a_newline_keeps_the_file_without_one() {
        assert_eq!(down("a|\nb"), "b\na|");
        assert_eq!(up("a\nb|"), "b|\na");
        assert_eq!(down("[a\n]b"), "b\n[a]");
        // The empty line after a final newline is a line.
        assert_eq!(down("a\nb|\n"), "a\n\nb|");
    }

    #[test]
    fn groups_that_touch_move_as_one_and_others_apart() {
        assert_eq!(down("a|\nb|\nc\nd"), "c\na|\nb|\nd");
        assert_eq!(down("a|\nb\nc|\nd"), "b\na|\nd\nc|");
        assert_eq!(down("a|b|\nc"), "c\na|b|");
        // One at the edge stays.
        assert_eq!(up("a|\nb\nc|"), "a|\nc|\nb");
        assert_eq!(down("a|\nb\nc*|"), "b\na|\nc*|");
    }

    #[test]
    fn copies_leave_the_cursor_on_the_side_asked() {
        let copy = |text: &str, down| run(text, |t, s| copy_lines(t, s, down));
        assert_eq!(copy("a\nb|c\nd", true), "a\nbc\nb|c\nd");
        assert_eq!(copy("a\nb|c\nd", false), "a\nb|c\nbc\nd");
        assert_eq!(copy("[a\nb]", true), "a\nb\n[a\nb]");
        assert_eq!(copy("<a\nb]", false), "<a\nb]\na\nb");
        assert_eq!(copy("[a\n]b", true), "a\n[a\n]b");
        assert_eq!(copy("[a\n]b", false), "[a\n]a\nb");
        // Two cursors on a line copy it once.
        assert_eq!(copy("a|b|", true), "ab\na|b|");
        assert_eq!(copy("é|\n🦀*|", true), "é\né|\n🦀\n🦀*|");
        assert_eq!(copy("é|\n🦀|", false), "é|\né\n🦀|\n🦀");
        assert_eq!(copy("|", true), "\n|");
    }

    #[test]
    fn a_selection_is_repeated_and_a_cursor_copies_its_line() {
        assert_eq!(run("a [bé] c", duplicate), "a bé[bé] c");
        assert_eq!(run("<a\n]b", duplicate), "a\n<a\n]b");
        assert_eq!(run("a|b\nc", duplicate), "ab\na|b\nc");
        assert_eq!(run("[a][b]", duplicate), "a[a]b[b]");
        assert_eq!(run("[a\n]b*|", duplicate), "a\n[a\n]b\nb*|");
        // The line is taken by the selection.
        assert_eq!(run("[a]b|", duplicate), "a[a]b|");
    }
}
