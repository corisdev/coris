//! Toggle Line Comment and Toggle Block Comment.

use std::ops::Range;
use std::path::Path;

use super::{Change, Changes, Edit, Sel, groups, merge};
use crate::doc::language_for;

/// How a language writes comments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommentForms {
    pub line: Option<&'static str>,
    pub block: Option<(&'static str, &'static str)>,
}

/// The comment forms of the file's language; none for plain text and JSON.
pub fn comment_forms(path: &Path) -> CommentForms {
    const C: CommentForms = CommentForms {
        line: Some("//"),
        block: Some(("/*", "*/")),
    };
    // Highlighted as JSON, which has no comments.
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jsonc"))
    {
        return C;
    }
    match language_for(path) {
        "rust" | "javascript" | "typescript" | "tsx" | "go" | "c" | "cpp" => C,
        "toml" | "yaml" | "bash" | "python" => CommentForms {
            line: Some("#"),
            block: None,
        },
        "css" => CommentForms { line: None, ..C },
        "html" | "markdown" => CommentForms {
            line: None,
            block: Some(("<!--", "-->")),
        },
        _ => CommentForms::default(),
    }
}

/// Comments the lines the selections touch, or takes the comments off when
/// every line that is not blank has one. A language with only a block form
/// wraps each line in it.
pub fn toggle_line_comment(text: &str, sels: &[Sel], forms: &CommentForms) -> Option<Edit> {
    let mut changes = Vec::new();
    for group in groups(text, sels, false) {
        // Each line that is not blank: where it is, without its indent.
        let mut lines = Vec::new();
        let mut at = group.start;
        for line in text[group].split('\n') {
            if !line.trim().is_empty() {
                let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
                lines.push((at, indent, line[indent..].trim_end()));
            }
            at += line.len() + 1;
        }
        if let Some(mark) = forms.line {
            if lines.iter().all(|(_, _, code)| code.starts_with(mark)) {
                for (at, indent, code) in lines {
                    let start = at + indent;
                    let len = mark.len() + usize::from(code[mark.len()..].starts_with(' '));
                    changes.push(Change::delete(start..start + len));
                }
            } else {
                let column = lines.iter().map(|(_, indent, _)| *indent).min();
                let column = column.unwrap_or_default();
                for (at, _, _) in lines {
                    changes.push(Change::insert(at + column, format!("{mark} "), true));
                }
            }
        } else {
            let (open, close) = forms.block?;
            let wrapped = lines.iter().all(|(_, _, code)| inner(code, open, close));
            for (at, indent, code) in lines {
                let range = at + indent..at + indent + code.len();
                if wrapped {
                    changes.extend(unwrap(text, range, open, close));
                } else {
                    changes.extend(wrap(range, open, close));
                }
            }
        }
    }
    finish(text, sels, changes)
}

/// Wraps each selection in a block comment, or unwraps it when the comment
/// is just inside or just around it. A cursor gets an empty comment around
/// it.
pub fn toggle_block_comment(text: &str, sels: &[Sel], forms: &CommentForms) -> Option<Edit> {
    let (open, close) = forms.block?;
    let sels = merge(sels);
    let mut in_order: Vec<_> = sels.iter().map(|sel| sel.range.clone()).collect();
    in_order.sort_by_key(|range| range.start);
    let mut changes: Vec<Change> = Vec::new();
    for range in in_order {
        let comment = if inner(&text[range.clone()], open, close) {
            Some(range.clone())
        } else {
            around(text, &range, open, close)
        };
        let new = match comment {
            Some(comment) => unwrap(text, comment, open, close),
            None => wrap(range, open, close),
        };
        // Two cursors in one comment take it off once.
        let end = changes.last().map_or(0, |c| c.at.end);
        if new[0].at.start >= end {
            changes.extend(new);
        }
    }
    finish(text, &sels, changes)
}

/// `code` is one block comment.
fn inner(code: &str, open: &str, close: &str) -> bool {
    code.len() >= open.len() + close.len() && code.starts_with(open) && code.ends_with(close)
}

/// The comment whose text is exactly `range`, but for a space at each side.
fn around(text: &str, range: &Range<usize>, open: &str, close: &str) -> Option<Range<usize>> {
    let before = &text[..range.start];
    let after = &text[range.end..];
    let start = before.strip_suffix(' ').unwrap_or(before);
    let start = [start, before].into_iter().find(|b| b.ends_with(open))?;
    let spaces = usize::from(after.starts_with(' '));
    let skip = [spaces, 0]
        .into_iter()
        .find(|&n| after[n..].starts_with(close))?;
    Some(start.len() - open.len()..range.end + skip + close.len())
}

fn wrap(range: Range<usize>, open: &str, close: &str) -> [Change; 2] {
    [
        Change::insert(range.start, format!("{open} "), true),
        Change::insert(range.end, format!(" {close}"), false),
    ]
}

/// Takes off the marks at both ends of `comment`, each with one space.
fn unwrap(text: &str, comment: Range<usize>, open: &str, close: &str) -> [Change; 2] {
    let mut inside = comment.start + open.len()..comment.end - close.len();
    if text[inside.clone()].starts_with(' ') {
        inside.start += 1;
    }
    if text[inside.clone()].ends_with(' ') {
        inside.end -= 1;
    }
    [
        Change::delete(comment.start..inside.start),
        Change::delete(inside.end..comment.end),
    ]
}

fn finish(text: &str, sels: &[Sel], changes: Vec<Change>) -> Option<Edit> {
    let changes = Changes::new(changes);
    let sels = sels.iter().map(|sel| changes.map_sel(sel)).collect();
    changes.into_edit(text, sels)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{applied, marked};
    use super::*;

    fn forms(name: &str) -> CommentForms {
        comment_forms(Path::new(name))
    }

    fn line(name: &str, text: &str) -> String {
        let (text, sels) = marked(text);
        match toggle_line_comment(&text, &sels, &forms(name)) {
            Some(edit) => applied(&text, &edit),
            None => "none".into(),
        }
    }

    /// CSS, whose marks do not clash with those of `marked`.
    fn block(text: &str) -> String {
        let text = text.replace("/*", "/~").replace("*/", "~/");
        let (text, sels) = marked(&text);
        let tilde = CommentForms {
            line: None,
            block: Some(("/~", "~/")),
        };
        match toggle_block_comment(&text, &sels, &tilde) {
            Some(edit) => applied(&text, &edit)
                .replace("/~", "/*")
                .replace("~/", "*/"),
            None => "none".into(),
        }
    }

    #[test]
    fn every_language_with_comments_has_its_forms() {
        let c = (Some("//"), Some(("/*", "*/")));
        for name in [
            "a.rs", "a.js", "a.jsx", "a.ts", "a.tsx", "a.go", "a.c", "a.h", "a.cpp", "a.jsonc",
            "a.JSONC",
        ] {
            assert_eq!((forms(name).line, forms(name).block), c, "{name}");
        }
        for name in ["a.toml", "Cargo.lock", "a.yml", "a.sh", "a.py"] {
            assert_eq!((forms(name).line, forms(name).block), (Some("#"), None));
        }
        assert_eq!(forms("a.css").line, None);
        assert_eq!(forms("a.css").block, c.1);
        for name in ["a.html", "a.md"] {
            assert_eq!(forms(name).line, None);
            assert_eq!(forms(name).block, Some(("<!--", "-->")));
        }
        for name in ["a.json", "a.txt", "Makefile", "a"] {
            assert_eq!(forms(name), CommentForms::default(), "{name}");
        }
    }

    #[test]
    fn lines_are_commented_at_the_least_indent_and_back() {
        let before = "[fn a() {\n    b();\n\n  \n}]\n";
        let after = "// [fn a() {\n//     b();\n\n  \n// }]\n";
        assert_eq!(line("a.rs", before), after);
        assert_eq!(line("a.rs", after), before);
        assert_eq!(line("a.rs", "  [a\n    b]\n"), "  // [a\n  //   b]\n");
        // Tabs and spaces: the column counts characters.
        assert_eq!(line("a.py", "\t[a\n  b]"), "\t# [a\n #  b]");
    }

    #[test]
    fn some_commented_lines_get_a_second_comment() {
        assert_eq!(line("a.rs", "[// a\nb]"), "// [// a\n// b]");
        assert_eq!(line("a.rs", "[//a\n  //  b]"), "[a\n   b]");
    }

    #[test]
    fn a_line_the_selection_only_ends_on_is_left() {
        assert_eq!(line("a.rs", "[a\n]b"), "// [a\n]b");
        assert_eq!(line("a.rs", "[a\nb\n]"), "// [a\n// b\n]");
    }

    #[test]
    fn blank_lines_and_languages_without_comments_do_nothing() {
        assert_eq!(line("a.rs", "a\n  |\nb"), "none");
        assert_eq!(line("a.txt", "a|"), "none");
        assert_eq!(line("a.json", "a|"), "none");
    }

    #[test]
    fn each_cursor_comments_its_line_and_a_shared_line_once() {
        assert_eq!(line("a.rs", "a|\nb\nc|"), "// a|\nb\n// c|");
        assert_eq!(line("a.rs", "a|b|c"), "// a|b|c");
        assert_eq!(line("a.rs", "|é🦀"), "// |é🦀");
    }

    #[test]
    fn a_block_form_wraps_each_line() {
        assert_eq!(line("a.html", "  a|\n").replace("|", ""), "  <!-- a -->\n");
        let (text, sels) = marked("[p\n\n  q ]");
        let edit = toggle_line_comment(&text, &sels, &forms("a.md")).unwrap();
        let new = edit.text.clone() + &text[edit.span.end..];
        assert_eq!(new, "<!-- p -->\n\n  <!-- q --> ");
        let back = toggle_line_comment(&new, &edit.selections, &forms("a.md")).unwrap();
        assert_eq!(back.text + &new[back.span.end..], text);
        // An empty comment has one space for both sides.
        let (text, sels) = ("<!-- -->", [Sel::new(0..0, false)]);
        let edit = toggle_line_comment(text, &sels, &forms("a.md")).unwrap();
        assert_eq!(edit.text, "");
    }

    #[test]
    fn a_selection_is_wrapped_and_unwrapped() {
        assert_eq!(block("a [b é] c"), "a /* [b é] */ c");
        assert_eq!(block("a /* [b é] */ c"), "a [b é] c");
        assert_eq!(block("a [/* b é */] c"), "a [b é] c");
        assert_eq!(block("a /*[b]*/ c"), "a [b] c");
        assert_eq!(block("<a\nb]"), "/* <a\nb] */");
    }

    #[test]
    fn a_cursor_gets_an_empty_comment() {
        assert_eq!(block("a|b"), "a/* | */b");
        assert_eq!(block("a/* | */b"), "a|b");
        assert_eq!(block("a|\n*|b"), "a/* | */\n/* *| */b");
    }

    #[test]
    fn selections_that_touch_are_wrapped_apart() {
        assert_eq!(block("[a][b]"), "/* [a] *//* [b] */");
    }
}
