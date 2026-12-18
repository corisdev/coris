//! Coris's copy of an open document and UTF-16 positions (research R4,
//! data-model.md `Document`, `Edit`).

use std::ops::Range;

use lsp_types::{Position, TextDocumentContentChangeEvent};

/// One change to a document, in UTF-8 byte offsets of the text *before*
/// the change, as the editor reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Document {
    text: String,
    line_starts: Vec<usize>,
    version: i32,
}

impl Document {
    pub fn new(text: String) -> Self {
        let line_starts = line_starts(&text);
        Self {
            text,
            line_starts,
            version: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn version(&self) -> i32 {
        self.version
    }

    /// Applies `edits` in order, bumps the version once, and returns the
    /// same edits as LSP changes (each against the text before it).
    pub fn apply(&mut self, edits: &[Edit]) -> Vec<TextDocumentContentChangeEvent> {
        let mut changes = Vec::with_capacity(edits.len());
        for edit in edits {
            let start = self.floor(edit.range.start);
            let end = self.floor(edit.range.end.max(edit.range.start));
            changes.push(TextDocumentContentChangeEvent {
                range: Some(lsp_types::Range {
                    start: self.position(start),
                    end: self.position(end),
                }),
                range_length: None,
                text: edit.text.clone(),
            });
            self.text.replace_range(start..end, &edit.text);
            self.line_starts = line_starts(&self.text);
        }
        self.version += 1;
        changes
    }

    /// The largest char boundary at or below `offset`, within the text.
    fn floor(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.text.len());
        while !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn line_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= offset) - 1
    }

    /// The end of `line`'s text, before its line break.
    fn line_end(&self, line: usize) -> usize {
        let end = self
            .line_starts
            .get(line + 1)
            .map_or(self.text.len(), |next| next - 1);
        let start = self.line_starts[line];
        if end > start && self.text.as_bytes()[end - 1] == b'\r' {
            end - 1
        } else {
            end
        }
    }

    /// A byte offset as a UTF-16 LSP position.
    pub fn position(&self, offset: usize) -> Position {
        let offset = self.floor(offset);
        let line = self.line_of(offset);
        let start = self.line_starts[line];
        let character = self.text[start..offset].encode_utf16().count();
        Position::new(line as u32, character as u32)
    }

    /// A UTF-16 LSP position as a byte offset, clamped to the line and the
    /// text.
    pub fn offset(&self, position: Position) -> usize {
        let line = position.line as usize;
        if line >= self.line_starts.len() {
            return self.text.len();
        }
        let start = self.line_starts[line];
        let end = self.line_end(line);
        let mut units = 0usize;
        for (i, c) in self.text[start..end].char_indices() {
            if units >= position.character as usize {
                return start + i;
            }
            units += c.len_utf16();
        }
        end
    }

    pub fn range(&self, range: lsp_types::Range) -> Range<usize> {
        let start = self.offset(range.start);
        start..self.offset(range.end).max(start)
    }

    /// 1-based line and column (in characters) of a byte offset, for lists.
    pub fn line_column(&self, offset: usize) -> (u32, u32) {
        let offset = self.floor(offset);
        let line = self.line_of(offset);
        let column = self.text[self.line_starts[line]..offset].chars().count();
        (line as u32 + 1, column as u32 + 1)
    }

    /// The text of the line holding `offset`, without its line break.
    pub fn line_text(&self, offset: usize) -> &str {
        let line = self.line_of(self.floor(offset));
        &self.text[self.line_starts[line]..self.line_end(line)]
    }
}

/// The one edit that turns `old` into `new`: the differing span between
/// their common start and end, on character boundaries. `None` when equal.
pub(crate) fn diff(old: &str, new: &str) -> Option<Edit> {
    if old == new {
        return None;
    }
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let room = old.len().min(new.len()) - start;
    let mut tail = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(room)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - tail) || !new.is_char_boundary(new.len() - tail) {
        tail -= 1;
    }
    Some(Edit {
        range: start..old.len() - tail,
        text: new[start..new.len() - tail].to_owned(),
    })
}

fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units() {
        // "é" is 2 bytes, 1 unit; "😀" is 4 bytes, 2 units.
        let doc = Document::new("aé😀b\nx".into());
        assert_eq!(doc.position(0), Position::new(0, 0));
        assert_eq!(doc.position(3), Position::new(0, 2));
        assert_eq!(doc.position(7), Position::new(0, 4));
        assert_eq!(doc.position(8), Position::new(0, 5));
        assert_eq!(doc.position(9), Position::new(1, 0));
        assert_eq!(doc.position(10), Position::new(1, 1));
        // Inside a character: the start of it.
        assert_eq!(doc.position(5), Position::new(0, 2));
        for offset in [0, 1, 3, 7, 8, 9, 10] {
            assert_eq!(doc.offset(doc.position(offset)), offset);
        }
    }

    #[test]
    fn offsets_clamp_to_the_line_and_the_text() {
        let doc = Document::new("ab\r\ncd".into());
        assert_eq!(doc.offset(Position::new(0, 99)), 2, "before the CR");
        assert_eq!(doc.offset(Position::new(1, 1)), 5);
        assert_eq!(doc.offset(Position::new(9, 0)), 6);
        assert_eq!(doc.line_text(5), "cd");
        assert_eq!(doc.line_text(1), "ab");
        assert_eq!(doc.line_column(5), (2, 2));
    }

    #[test]
    fn apply_reports_each_edit_against_the_text_before_it() {
        let mut doc = Document::new("fn a() {}\n".into());
        let changes = doc.apply(&[
            Edit {
                range: 3..4,
                text: "main".into(),
            },
            Edit {
                range: 11..11,
                text: " 1 ".into(),
            },
        ]);
        assert_eq!(doc.text(), "fn main() { 1 }\n");
        assert_eq!(doc.version(), 1);
        let r0 = changes[0].range.unwrap();
        assert_eq!(
            (r0.start, r0.end),
            (Position::new(0, 3), Position::new(0, 4))
        );
        let r1 = changes[1].range.unwrap();
        assert_eq!(r1.start, Position::new(0, 11));
        assert_eq!(changes[1].text, " 1 ");
    }

    #[test]
    fn edits_across_lines_update_line_starts() {
        let mut doc = Document::new("a\nb\nc".into());
        doc.apply(&[Edit {
            range: 1..3,
            text: String::new(),
        }]);
        assert_eq!(doc.text(), "a\nc");
        assert_eq!(doc.position(2), Position::new(1, 0));
    }

    #[test]
    fn diff_finds_the_one_changed_span() {
        assert_eq!(diff("same", "same"), None);
        let edit = diff("let a = 1;", "let abc = 1;").unwrap();
        assert_eq!((edit.range, edit.text.as_str()), (5..5, "bc"));
        let edit = diff("aaa", "aa").unwrap();
        assert_eq!((edit.range, edit.text.as_str()), (2..3, ""));
        // Multi-byte characters sharing a first byte stay whole.
        let edit = diff("é", "è").unwrap();
        assert_eq!((edit.range, edit.text.as_str()), (0..2, "è"));
        let mut doc = Document::new("héllo wörld".into());
        let new = "héllo there wörld";
        doc.apply(&[diff(doc.text(), new).unwrap()]);
        assert_eq!(doc.text(), new);
    }
}
