//! The commands that only select: line ends, occurrences, brackets.

use std::ops::Range;

use super::{Sel, merge, touched};

/// A cursor at the end of every line the selections touch, the one on the
/// line of the active cursor first.
pub fn line_ends(text: &str, sels: &[Sel]) -> Vec<Sel> {
    let mut out = Vec::new();
    for (i, sel) in sels.iter().enumerate() {
        let lines = touched(text, sel);
        let from = out.len();
        let mut at = lines.start;
        for line in text[lines.clone()].split('\n') {
            at += line.len();
            out.push(Sel::new(at..at, false));
            at += 1;
        }
        if i == 0 && !sel.reversed {
            // The active cursor is on the last of them.
            out[from..].rotate_right(1);
        }
    }
    merge(&out)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The word at `offset` or ending there.
pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let start = text[..offset].trim_end_matches(is_word).len();
    let end = text.len() - text[offset..].trim_start_matches(is_word).len();
    (start < end).then_some(start..end)
}

/// Every occurrence of `needle`, same case, in the order of the text.
pub fn occurrences(text: &str, needle: &str, whole_word: bool) -> Vec<Range<usize>> {
    find(text, 0, needle, whole_word).collect()
}

fn find<'a>(
    text: &'a str,
    from: usize,
    needle: &'a str,
    whole_word: bool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let found = (!needle.is_empty()).then(|| text[from..].match_indices(needle));
    found
        .into_iter()
        .flatten()
        .map(move |(at, _)| from + at..from + at + needle.len())
        .filter(move |range| {
            !whole_word
                || !(text[..range.start].ends_with(is_word)
                    || text[range.end..].starts_with(is_word))
        })
}

/// The first occurrence after the active selection that is not selected yet,
/// from the top after the end; `None` once all are.
pub fn next_occurrence(
    text: &str,
    sels: &[Sel],
    needle: &str,
    whole_word: bool,
) -> Option<Range<usize>> {
    let from = sels.first()?.range.end;
    let mut selected: Vec<&Range<usize>> = sels.iter().map(|s| &s.range).collect();
    selected.sort_by_key(|r| r.start);
    let free = |range: &Range<usize>| {
        let at = selected.partition_point(|s| s.end <= range.start);
        selected.get(at).is_none_or(|s| s.start >= range.end)
    };
    find(text, from, needle, whole_word)
        .find(free)
        .or_else(|| find(text, 0, needle, whole_word).find(free))
}

/// The pairs of brackets in one kind of place: inside `not_code[region]`, or
/// in the code around all of them. Unmatched brackets are passed over.
fn pairs(text: &str, not_code: &[Range<usize>], region: Option<usize>) -> Vec<Range<usize>> {
    let (mut open, mut out) = (Vec::new(), Vec::new());
    let mut scan = |part: Range<usize>| {
        for (at, c) in text[part.clone()].char_indices() {
            let at = part.start + at;
            let start = match c {
                '(' | '[' | '{' => {
                    open.push((c, at));
                    continue;
                }
                ')' => '(',
                ']' => '[',
                '}' => '{',
                _ => continue,
            };
            if let Some(i) = open.iter().rposition(|(c, _)| *c == start) {
                out.push(open[i].1..at);
                open.truncate(i);
            }
        }
    };
    if let Some(region) = region {
        scan(not_code[region].clone());
    } else {
        let mut from = 0;
        for skip in not_code {
            scan(from..skip.start.max(from));
            from = skip.end.max(from);
        }
        scan(from..text.len());
    }
    out
}

/// The string or comment that holds the character at `offset`.
fn region(not_code: &[Range<usize>], offset: usize) -> Option<usize> {
    let at = not_code.partition_point(|r| r.end <= offset);
    not_code
        .get(at)
        .is_some_and(|r| r.start <= offset)
        .then_some(at)
}

/// Where the bracket that matches the one beside `offset` is; without one
/// there, the closing bracket of the pair around `offset`. `not_code` are the
/// strings and comments, in order: their brackets match only each other.
pub fn matching_bracket(text: &str, offset: usize, not_code: &[Range<usize>]) -> Option<usize> {
    let after = text[offset..].chars().next().map(|c| (offset, c));
    let before = text[..offset].char_indices().next_back();
    let code = pairs(text, not_code, None);
    for (at, _) in [after, before]
        .into_iter()
        .flatten()
        .filter(|(_, c)| "()[]{}".contains(*c))
    {
        let region = region(not_code, at);
        let inside = region.map(|r| pairs(text, not_code, Some(r)));
        let pair = inside.as_ref().unwrap_or(&code).iter().find_map(|pair| {
            if pair.start == at {
                Some(pair.end)
            } else {
                (pair.end == at).then_some(pair.start)
            }
        });
        if pair.is_some() {
            return pair;
        }
    }
    let inside = region(not_code, offset).map(|r| pairs(text, not_code, Some(r)));
    [inside.as_ref(), Some(&code)]
        .into_iter()
        .flatten()
        .find_map(|pairs| {
            pairs
                .iter()
                .filter(|pair| pair.start < offset && offset <= pair.end)
                .min_by_key(|pair| pair.len())
        })
        .map(|pair| pair.end)
}

/// The next larger selection: the word, the text inside the nearest
/// brackets, the same with the brackets, each pair around it, the whole
/// text. The whole text stays as it is.
pub fn expand(text: &str, sel: &Sel, not_code: &[Range<usize>]) -> Sel {
    let at = &sel.range;
    let mut around = pairs(text, not_code, None);
    if let Some(region) = region(not_code, at.start) {
        around.extend(pairs(text, not_code, Some(region)));
    }
    let brackets = around
        .into_iter()
        .filter(|pair| pair.start < at.start && at.end <= pair.end)
        .flat_map(|pair| [pair.start + 1..pair.end, pair.start..pair.end + 1]);
    let range = word_at(text, at.start)
        .into_iter()
        .chain(brackets)
        .filter(|r| r.start <= at.start && at.end <= r.end && r.len() > at.len())
        .min_by_key(|r| r.len())
        .unwrap_or(0..text.len());
    if range == *at {
        return sel.clone();
    }
    Sel::new(range, false)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{marked, show};
    use super::*;

    #[test]
    fn every_line_of_a_selection_gets_a_cursor_at_its_end() {
        let run = |text: &str| {
            let (text, sels) = marked(text);
            show(&text, &line_ends(&text, &sels))
        };
        assert_eq!(run("a[b\n\né]f\ng"), "ab|\n|\néf*|\ng");
        assert_eq!(run("a<b\n\né]f\ng"), "ab|\n|\néf|\ng");
        assert_eq!(run("[ab\n]c"), "ab|\nc");
        assert_eq!(run("a|b\n[c]d"), "ab|\ncd|");
        assert_eq!(run("a|b|"), "ab|");
    }

    #[test]
    fn a_word_is_letters_digits_and_underscores() {
        let word = |marks: &str| {
            let (text, sels) = marked(marks);
            word_at(&text, sels[0].range.start).map(|r| text[r].to_string())
        };
        assert_eq!(word("a fo|o_1-b").as_deref(), Some("foo_1"));
        assert_eq!(word("|foo").as_deref(), Some("foo"));
        assert_eq!(word("foo|.").as_deref(), Some("foo"));
        assert_eq!(word("đư|ờng dây").as_deref(), Some("đường"));
        assert_eq!(word("a + | b"), None);
        assert_eq!(word("|"), None);
    }

    #[test]
    fn occurrences_keep_case_and_word_edges() {
        let text = "id Id idx _id id";
        assert_eq!(occurrences(text, "id", true), [0..2, 14..16]);
        assert_eq!(occurrences(text, "id", false).len(), 4);
        assert_eq!(occurrences("được đượcx được", "được", true).len(), 2);
        assert!(occurrences(text, "", false).is_empty());
        assert_eq!(occurrences("aaa", "aa", false).len(), 1);
    }

    #[test]
    fn the_next_occurrence_wraps_until_all_are_selected() {
        let text = "id id idx id";
        let mut sels = vec![Sel::new(3..5, false)];
        for expected in [10..12, 0..2] {
            let next = next_occurrence(text, &sels, "id", true).unwrap();
            assert_eq!(next, expected);
            sels.insert(0, Sel::new(next, false));
        }
        assert_eq!(next_occurrence(text, &sels, "id", true), None);
        assert_eq!(next_occurrence(text, &sels, "id", false), Some(6..8));
    }

    fn strings(text: &str) -> Vec<Range<usize>> {
        let quotes: Vec<usize> = text.match_indices('"').map(|(at, _)| at).collect();
        quotes.chunks(2).map(|q| q[0]..q[1] + 1).collect()
    }

    fn go(marks: &str) -> Option<usize> {
        let (text, sels) = marked(marks);
        matching_bracket(&text, sels[0].range.start, &strings(&text))
    }

    // `marked` reads `[` and `]` itself, so these texts use the others.
    #[test]
    fn a_bracket_goes_to_the_one_that_matches() {
        assert_eq!(go("a |{ (b) }"), Some(8));
        assert_eq!(go("a {| (b) }"), Some(8));
        assert_eq!(go("a { (b) |}"), Some(2));
        assert_eq!(go("a { (b) }|"), Some(2));
        assert_eq!(go("a { (b)| }"), Some(4));
        assert_eq!(matching_bracket("[é]", 0, &[]), Some(3));
        // Inside a pair: its end.
        assert_eq!(go("a { b| (c) }"), Some(10));
        assert_eq!(go("a |b (c)"), None);
        assert_eq!(go("a |) b"), None);
        assert_eq!(go("|"), None);
    }

    #[test]
    fn brackets_in_strings_match_only_each_other() {
        assert_eq!(go(r#"|(a ")" b)"#), Some(8));
        assert_eq!(go(r#"(a "|(x)" b)"#), Some(6));
        // Alone in its string: the pair around the string.
        assert_eq!(go(r#"(a "|)" b)"#), Some(8));
        // With no grammar every bracket counts.
        assert_eq!(matching_bracket("(a \")\" b)", 0, &[]), Some(4));
    }

    #[test]
    fn a_bracket_with_no_pair_does_not_hide_the_others() {
        assert_eq!(go("|{ ( }"), Some(4));
        assert_eq!(go("|( } )"), Some(4));
    }

    #[test]
    fn a_selection_grows_to_the_whole_text() {
        let text = "fn a() { b(foo, \"x)\"); }\n";
        let not_code = strings(text);
        let at = text.find("oo").unwrap();
        let mut sel = Sel::new(at..at, false);
        let mut steps = Vec::new();
        loop {
            let next = expand(text, &sel, &not_code);
            if next == sel {
                break;
            }
            steps.push(text[next.range.clone()].to_string());
            sel = next;
        }
        assert_eq!(
            steps,
            [
                "foo",
                "foo, \"x)\"",
                "(foo, \"x)\")",
                " b(foo, \"x)\"); ",
                "{ b(foo, \"x)\"); }",
                text
            ]
        );
        // An empty pair has no inside to select.
        assert_eq!(expand("a()", &Sel::new(2..2, false), &[]).range, 1..3);
        assert_eq!(expand("", &Sel::new(0..0, false), &[]).range, 0..0);
        // Part of a word grows to the word.
        assert_eq!(expand("đường b", &Sel::new(2..4, true), &[]).range, 0..9);
    }
}
