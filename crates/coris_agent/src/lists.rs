//! Lists in the draft (`037`): "- " at the start of a line becomes a "• "
//! bullet, a line break on a bullet or a "1. " item starts the next one, and
//! Tab moves an item one level in. Plain functions over the draft's text and
//! caret (byte offsets); the composer applies the edit they return.

use std::ops::Range;

/// The bullet "- " turns into.
pub const BULLET: &str = "\u{2022} ";

/// Replace `range` with `text`, then put the caret at `caret`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftEdit {
    pub range: Range<usize>,
    pub text: String,
    pub caret: usize,
}

/// A list item's start: its indent and its marker.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    indent: usize,
    /// `None` for a bullet, else the item's number.
    number: Option<u32>,
    /// Bytes of the marker, its space included.
    marker_len: usize,
}

impl Item {
    fn next_marker(&self) -> String {
        match self.number {
            None => BULLET.to_owned(),
            Some(n) => format!("{}. ", n.saturating_add(1)),
        }
    }
}

fn line_bounds(text: &str, caret: usize) -> Option<Range<usize>> {
    if !text.is_char_boundary(caret) {
        return None;
    }
    let start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let end = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
    Some(start..end)
}

fn item(line: &str) -> Option<Item> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    if rest.starts_with(BULLET) {
        return Some(Item {
            indent,
            number: None,
            marker_len: BULLET.len(),
        });
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 && rest[digits..].starts_with(". ") {
        return Some(Item {
            indent,
            number: rest[..digits].parse().ok(),
            marker_len: digits + 2,
        });
    }
    None
}

/// After a space is typed: "- " at the start of a line (after any indent)
/// becomes a bullet.
pub fn on_space(text: &str, caret: usize) -> Option<DraftEdit> {
    let line = line_bounds(text, caret)?;
    let typed = &text[line.start..caret];
    let indent = typed.len() - typed.trim_start_matches(' ').len();
    if &typed[indent..] != "- " {
        return None;
    }
    let start = line.start + indent;
    Some(DraftEdit {
        range: start..caret,
        text: BULLET.to_owned(),
        caret: start + BULLET.len(),
    })
}

/// A line break typed on a list item: the next item starts on the new line,
/// at the same indent. On an empty item the list ends instead: its marker
/// goes and no line is added.
pub fn on_newline(text: &str, caret: usize) -> Option<DraftEdit> {
    let line = line_bounds(text, caret)?;
    let item = item(&text[line.clone()])?;
    let content = line.start + item.indent + item.marker_len;
    if caret < content {
        return None;
    }
    if text[content..line.end].trim().is_empty() {
        return Some(DraftEdit {
            range: line.clone(),
            text: String::new(),
            caret: line.start,
        });
    }
    let inserted = format!("\n{}{}", " ".repeat(item.indent), item.next_marker());
    Some(DraftEdit {
        range: caret..caret,
        caret: caret + inserted.len(),
        text: inserted,
    })
}

/// Tab on a list item: the item moves one level in, its caret with it. A
/// numbered item starts over at 1 at its new level.
pub fn on_tab(text: &str, caret: usize) -> Option<DraftEdit> {
    let line = line_bounds(text, caret)?;
    let item = item(&text[line.clone()])?;
    let marker = match item.number {
        None => BULLET.to_owned(),
        Some(_) => "1. ".to_owned(),
    };
    let old = item.indent + item.marker_len;
    // In under the text of the item above: past "• " or "1. ".
    let step = match item.number {
        None => 2,
        Some(_) => item.marker_len,
    };
    let new = format!("{}{marker}", " ".repeat(item.indent + step));
    let after = (caret - line.start).saturating_sub(old);
    let caret = line.start + new.len() + after;
    Some(DraftEdit {
        range: line.start..line.start + old,
        text: new,
        caret,
    })
}

/// The draft as it is sent: bullets go back to markdown "- ".
pub fn to_markdown(text: &str) -> String {
    text.lines()
        .map(|line| match item(line) {
            Some(Item {
                indent,
                number: None,
                marker_len,
            }) => format!("{}- {}", &line[..indent], &line[indent + marker_len..]),
            _ => line.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies `edit` to `text`; returns the text and the caret.
    fn apply(text: &str, edit: DraftEdit) -> (String, usize) {
        let mut out = text.to_owned();
        out.replace_range(edit.range, &edit.text);
        (out, edit.caret)
    }

    #[test]
    fn dash_space_at_the_start_of_a_line_becomes_a_bullet() {
        let edit = on_space("- ", 2).unwrap();
        assert_eq!(apply("- ", edit), ("• ".into(), "• ".len()));
        let text = "first\n  - ";
        let (out, caret) = apply(text, on_space(text, text.len()).unwrap());
        assert_eq!(out, "first\n  • ");
        assert_eq!(caret, out.len());
        // Not inside a line, and not a second dash.
        assert_eq!(on_space("a - ", 4), None);
        assert_eq!(on_space("-- ", 3), None);
        assert_eq!(on_space("x", 1), None);
    }

    #[test]
    fn a_line_break_on_an_item_starts_the_next_one() {
        let text = "• one";
        assert_eq!(
            apply(text, on_newline(text, text.len()).unwrap()).0,
            "• one\n• "
        );
        let text = "  1. one";
        assert_eq!(
            apply(text, on_newline(text, text.len()).unwrap()).0,
            "  1. one\n  2. "
        );
        let text = "9. x\nnext";
        assert_eq!(
            apply(text, on_newline(text, 4).unwrap()).0,
            "9. x\n10. \nnext"
        );
        // Not a list, or the caret before the content: a plain line break.
        assert_eq!(on_newline("plain", 5), None);
        assert_eq!(on_newline("1.5 ", 4), None);
        assert_eq!(on_newline("• one", 0), None);
        assert_eq!(on_newline("• one", 1), None, "inside a character");
    }

    #[test]
    fn a_line_break_on_an_empty_item_ends_the_list() {
        let text = "• one\n• ";
        let (out, caret) = apply(text, on_newline(text, text.len()).unwrap());
        assert_eq!(out, "• one\n");
        assert_eq!(caret, out.len());
        let text = "1. a\n2. ";
        assert_eq!(
            apply(text, on_newline(text, text.len()).unwrap()).0,
            "1. a\n"
        );
    }

    #[test]
    fn tab_moves_an_item_in_with_its_caret() {
        let text = "• one\n• two";
        let (out, caret) = apply(text, on_tab(text, text.len()).unwrap());
        assert_eq!(out, "• one\n  • two");
        assert_eq!(caret, out.len());
        let text = "1. a\n2. b";
        let (out, caret) = apply(text, on_tab(text, text.len()).unwrap());
        assert_eq!(out, "1. a\n   1. b");
        assert_eq!(caret, out.len());
        assert_eq!(on_tab("plain", 0), None);
    }

    #[test]
    fn bullets_are_sent_as_markdown() {
        assert_eq!(
            to_markdown("• a\n  • b\n1. c\nd • e"),
            "- a\n  - b\n1. c\nd • e"
        );
    }
}
