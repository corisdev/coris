//! What a formatter changed, as small edits, so the cursor stays on its code
//! (research R10).

use std::ops::Range;
use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

/// How long the comparison looks for small edits.
const LIMIT: Duration = Duration::from_millis(200);

/// The edits that turn `old` into `new`, in order: ranges in bytes of `old`.
/// Lines are compared first, then the words of the lines that differ.
pub fn edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    edits_until(old, new, Instant::now() + LIMIT)
}

fn edits_until(old: &str, new: &str, deadline: Instant) -> Vec<(Range<usize>, String)> {
    let lines = |text| pieces(text, |_, c| c == '\n');
    let mut out: Vec<(Range<usize>, String)> = Vec::new();
    for (from, to) in changed(old, new, &lines(old), &lines(new), deadline) {
        let (a, b) = (&old[from.clone()], &new[to]);
        for (inner, text) in changed(a, b, &words(a), &words(b), deadline) {
            let range = from.start + inner.start..from.start + inner.end;
            out.push((range, b[text].to_owned()));
        }
    }
    out
}

/// The ranges that differ, in bytes of `old` and of `new`.
fn changed(
    old: &str,
    new: &str,
    a: &[Range<usize>],
    b: &[Range<usize>],
    deadline: Instant,
) -> Vec<(Range<usize>, Range<usize>)> {
    let texts = |text: &'_ str, pieces: &[Range<usize>]| -> Vec<String> {
        pieces.iter().map(|r| text[r.clone()].to_owned()).collect()
    };
    let ops = capture_diff_slices_deadline(
        Algorithm::Myers,
        &texts(old, a),
        &texts(new, b),
        Some(deadline),
    );
    let bytes = |pieces: &[Range<usize>], at: Range<usize>, len: usize| {
        let start = pieces.get(at.start).map_or(len, |r| r.start);
        let end = pieces.get(at.end).map_or(len, |r| r.start);
        start..end
    };
    let mut out: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for op in ops {
        if matches!(op, DiffOp::Equal { .. }) {
            continue;
        }
        let from = bytes(a, op.old_range(), old.len());
        let to = bytes(b, op.new_range(), new.len());
        match out.last_mut() {
            // A removal next to an insertion is one edit.
            Some((f, t)) if f.end == from.start && t.end == to.start => {
                f.end = from.end;
                t.end = to.end;
            }
            _ => out.push((from, to)),
        }
    }
    out
}

/// `text` cut after each character that `ends` a piece.
fn pieces(text: &str, ends: impl Fn(&str, char) -> bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if ends(&text[end..], c) {
            out.push(start..end);
            start = end;
        }
    }
    if start < text.len() {
        out.push(start..text.len());
    }
    out
}

/// Words, runs of white space, and every other character by itself.
fn words(text: &str) -> Vec<Range<usize>> {
    let kind = |c: char| match c {
        c if c.is_alphanumeric() || c == '_' => 1,
        c if c.is_whitespace() => 2,
        _ => 0,
    };
    pieces(text, |rest, c| {
        kind(c) == 0 || rest.chars().next().is_none_or(|next| kind(next) != kind(c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replace::moved;

    fn applied(old: &str, edits: &[(Range<usize>, String)]) -> String {
        let mut out = String::new();
        let mut at = 0;
        for (range, text) in edits {
            assert!(range.start >= at, "in order: {edits:?}");
            out.push_str(&old[at..range.start]);
            out.push_str(text);
            at = range.end;
        }
        out + &old[at..]
    }

    const TEXTS: [(&str, &str); 7] = [
        ("", "a\n"),
        ("a\n", ""),
        (
            "const a = 'x'\nfoo( a,b )\n",
            "const a = \"x\";\nfoo(a, b);\n",
        ),
        ("đặt  = 'ừ' ;\n\n\n// 日本\n", "đặt = \"ừ\";\n\n// 日本\n"),
        ("f(a, b, c)", "f(\n  a,\n  b,\n  c,\n);\n"),
        ("one\ntwo\nthree\n", "three\ntwo\none\n"),
        ("  a\n    b\n", "\ta\n\t\tb\n"),
    ];

    #[test]
    fn the_edits_give_the_new_text() {
        for (old, new) in TEXTS {
            assert_eq!(applied(old, &edits(old, new)), new);
            assert!(edits(new, new).is_empty());
        }
    }

    #[test]
    fn a_deadline_that_is_over_still_gives_the_new_text() {
        for (old, new) in TEXTS {
            assert_eq!(applied(old, &edits_until(old, new, Instant::now())), new);
        }
    }

    /// The cursor keeps its code where semicolons and quotes come and go.
    #[test]
    fn a_place_in_the_text_stays_on_its_code() {
        let old = "import a from 'a'\nconst  total=sum( items )\nreturn {total , currency}\n";
        let new = "import a from \"a\";\nconst total = sum(items);\nreturn { total, currency };\n";
        let made = edits(old, new);
        assert_eq!(applied(old, &made), new);
        for word in ["import", "total", "sum", "items", "return", "currency"] {
            let (from, to) = (old.find(word).unwrap(), new.find(word).unwrap());
            for inside in 1..word.len() {
                assert_eq!(moved(from + inside, &made), to + inside, "{word}");
            }
        }
    }
}
