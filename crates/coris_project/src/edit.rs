//! Edits that depend on lines or selections, as rules from a text and its
//! selections to a new text and new selections. The text has `\n` line
//! endings, as [`crate::doc`] hands it to the editor.

use std::ops::Range;

/// One selection in bytes; an empty range is a cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sel {
    pub range: Range<usize>,
    /// The cursor is at the start.
    pub reversed: bool,
}

/// One span to replace, and the selections in the text after it, in the
/// order they were given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub span: Range<usize>,
    pub text: String,
    pub selections: Vec<Sel>,
}

fn cursor(at: usize) -> Sel {
    Sel {
        range: at..at,
        reversed: false,
    }
}

/// The line `at` is on, without its line break.
fn line_at(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    start..end
}

/// The lines the cursors are on, each once, from the top.
fn cursor_lines(text: &str, sels: &[Sel]) -> Vec<Range<usize>> {
    let mut lines: Vec<_> = sels.iter().map(|s| line_at(text, s.range.start)).collect();
    lines.sort_by_key(|l| l.start);
    lines.dedup();
    lines
}

/// Cut with nothing selected, as in VS Code: the whole line of each cursor
/// goes. Returns the text to put on the clipboard, always ending in a line
/// break, and the edit. `None` with a selection, or with no text.
pub fn cut_lines(text: &str, sels: &[Sel]) -> Option<(String, Edit)> {
    if text.is_empty() || sels.is_empty() || sels.iter().any(|s| !s.range.is_empty()) {
        return None;
    }
    let lines = cursor_lines(text, sels);
    let mut cut = String::new();
    let mut gone: Vec<Range<usize>> = Vec::new();
    for line in &lines {
        cut.push_str(&text[line.clone()]);
        cut.push('\n');
        // The last line has no line break of its own: the one before it goes.
        let range = if line.end < text.len() {
            line.start..line.end + 1
        } else {
            line.start.saturating_sub(1)..line.end
        };
        match gone.last_mut() {
            Some(last) if range.start <= last.end => last.end = range.end,
            _ => gone.push(range),
        }
    }
    let span = gone.first()?.start..gone.last()?.end;
    let kept = gone
        .windows(2)
        .map(|pair| &text[pair[0].end..pair[1].start])
        .collect();
    let after = |at: usize| {
        let before: usize = gone.iter().map(|g| g.end.min(at) - g.start.min(at)).sum();
        cursor(at - before)
    };
    let mut selections: Vec<Sel> = Vec::new();
    for sel in sels {
        let sel = after(line_at(text, sel.range.start).start);
        if !selections.contains(&sel) {
            selections.push(sel);
        }
    }
    Some((
        cut,
        Edit {
            span,
            text: kept,
            selections,
        },
    ))
}

/// Paste of a line [`cut_lines`] took: it goes above the line of each
/// cursor, which stays at its place in the text. `None` with a selection or
/// when `line` is not one whole line; it is then pasted as any text.
pub fn paste_line(text: &str, sels: &[Sel], line: &str) -> Option<Edit> {
    if line.is_empty()
        || line.find('\n') != Some(line.len() - 1)
        || sels.is_empty()
        || sels.iter().any(|s| !s.range.is_empty())
    {
        return None;
    }
    let starts: Vec<usize> = cursor_lines(text, sels).iter().map(|l| l.start).collect();
    let span = *starts.first()?..*starts.last()?;
    let mut out = String::new();
    let mut from = span.start;
    for &start in &starts {
        out.push_str(&text[from..start]);
        out.push_str(line);
        from = start;
    }
    let selections = sels
        .iter()
        .map(|s| {
            let at = s.range.start;
            cursor(at + line.len() * starts.iter().filter(|start| **start <= at).count())
        })
        .collect();
    Some(Edit {
        span,
        text: out,
        selections,
    })
}

/// A quote or an opening bracket typed over a selection goes around it, as
/// in VS Code, and the same text stays selected. `None` when it replaces the
/// selection instead: any other character, a cursor with nothing selected,
/// only blanks selected, or a quote typed over a single quote.
pub fn surround(text: &str, sels: &[Sel], typed: char) -> Option<Edit> {
    let close = match typed {
        '"' | '\'' | '`' => typed,
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return None,
    };
    let replaces = |s: &Sel| {
        let selected = &text[s.range.clone()];
        selected.trim().is_empty() || (close == typed && matches!(selected, "\"" | "'" | "`"))
    };
    if sels.is_empty() || sels.iter().any(replaces) {
        return None;
    }
    let mut order: Vec<&Range<usize>> = sels.iter().map(|s| &s.range).collect();
    order.sort_by_key(|r| r.start);
    let span = order.first()?.start..order.last()?.end;
    let mut out = String::new();
    let mut from = span.start;
    for range in &order {
        out.push_str(&text[from..range.start]);
        out.push(typed);
        out.push_str(&text[(*range).clone()]);
        out.push(close);
        from = range.end;
    }
    let selections = sels
        .iter()
        .map(|s| {
            // Two characters for each selection above, and its own opening one.
            let shift = 1 + 2 * order.iter().filter(|r| r.start < s.range.start).count();
            Sel {
                range: s.range.start + shift..s.range.end + shift,
                reversed: s.reversed,
            }
        })
        .collect();
    Some(Edit {
        span,
        text: out,
        selections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `|` as a cursor and `<…>` as a selection.
    fn parse(marked: &str) -> (String, Vec<Sel>) {
        let (mut text, mut sels, mut open) = (String::new(), Vec::new(), 0);
        for c in marked.chars() {
            match c {
                '|' => sels.push(cursor(text.len())),
                '<' => open = text.len(),
                '>' => sels.push(Sel {
                    range: open..text.len(),
                    reversed: false,
                }),
                c => text.push(c),
            }
        }
        (text, sels)
    }

    /// The text after `edit`, marked as [`parse`] reads it.
    fn applied(text: &str, edit: &Edit) -> String {
        let mut out = text.to_owned();
        out.replace_range(edit.span.clone(), &edit.text);
        let mut marks: Vec<(usize, char)> = Vec::new();
        for s in &edit.selections {
            if s.range.is_empty() {
                marks.push((s.range.start, '|'));
            } else {
                marks.push((s.range.start, '<'));
                marks.push((s.range.end, '>'));
            }
        }
        marks.sort();
        for (at, mark) in marks.into_iter().rev() {
            out.insert(at, mark);
        }
        out
    }

    #[test]
    fn cut_takes_the_whole_line_of_each_cursor() {
        for (before, after, clipboard) in [
            ("a\nb|b\nc\n", "a\n|c\n", "bb\n"),
            ("|a\nb", "|b", "a\n"),
            // The last line takes the line break before it.
            ("a\nb|", "a|", "b\n"),
            ("a\n|", "a|", "\n"),
            ("on|e", "|", "one\n"),
            ("a\n|\nb", "a\n|b", "\n"),
            // Each line once, apart or together.
            ("a|a|\nb\nc|\nd", "|b\n|d", "aa\nc\n"),
            ("a\nb|\nc|\nd", "a\n|d", "b\nc\n"),
            ("đ|ường\nphố\n", "|phố\n", "đường\n"),
        ] {
            let (text, sels) = parse(before);
            let (cut, edit) = cut_lines(&text, &sels).expect(before);
            assert_eq!(applied(&text, &edit), after, "{before:?}");
            assert_eq!(cut, clipboard, "{before:?}");
        }
        for none in ["|", "a<b>c", "a|\n<b>"] {
            let (text, sels) = parse(none);
            assert_eq!(cut_lines(&text, &sels), None, "{none:?}");
        }
    }

    #[test]
    fn a_cut_line_is_pasted_above_the_cursor_s_line() {
        for (before, after) in [
            ("a\nb|b\n", "a\nx\nb|b\n"),
            ("|", "x\n|"),
            ("a|\nb\nc|", "x\na|\nb\nx\nc|"),
            ("a|a|", "x\na|a|"),
        ] {
            let (text, sels) = parse(before);
            let edit = paste_line(&text, &sels, "x\n").expect(before);
            assert_eq!(applied(&text, &edit), after, "{before:?}");
        }
        let (text, sels) = parse("a|");
        for other in ["", "x", "x\ny\n", "x\ny"] {
            assert_eq!(paste_line(&text, &sels, other), None, "{other:?}");
        }
        let (text, sels) = parse("<a>");
        assert_eq!(paste_line(&text, &sels, "x\n"), None);
    }

    #[test]
    fn a_quote_or_bracket_goes_around_the_selection() {
        for (before, typed, after) in [
            ("a <bc> d", '"', "a \"<bc>\" d"),
            ("<bc>", '\'', "'<bc>'"),
            ("<bc>", '`', "`<bc>`"),
            ("<bc>", '(', "(<bc>)"),
            ("<bc>", '[', "[<bc>]"),
            ("<bc>", '{', "{<bc>}"),
            ("<a\nb>", '"', "\"<a\nb>\""),
            ("<phố> <xá>", '"', "\"<phố>\" \"<xá>\""),
            ("<\">", '(', "(<\">)"),
        ] {
            let (text, sels) = parse(before);
            let edit = surround(&text, &sels, typed).expect(before);
            assert_eq!(applied(&text, &edit), after, "{before:?}");
        }
        for (before, typed) in [
            ("<a>", 'x'),
            ("<a>", ')'),
            ("a|", '"'),
            ("<a> b|", '"'),
            ("<  >", '"'),
            ("<'>", '"'),
        ] {
            let (text, sels) = parse(before);
            assert_eq!(surround(&text, &sels, typed), None, "{before:?}");
        }
    }

    #[test]
    fn the_active_selection_stays_first_and_keeps_its_direction() {
        let sels = [
            Sel {
                range: 2..3,
                reversed: true,
            },
            Sel {
                range: 0..1,
                reversed: false,
            },
        ];
        let edit = surround("a b", &sels, '"').unwrap();
        assert_eq!(edit.selections[0].range, 5..6);
        assert!(edit.selections[0].reversed);
        assert_eq!(edit.selections[1].range, 1..2);
    }
}
