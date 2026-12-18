//! Completion items and their local filtering (research R2, data-model.md
//! `CompletionItem`, `CompletionList`).

use std::ops::Range;

use coris_workspace::palette::score_text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    pub label: String,
    /// Short label: `fn`, `field`, `mod`…
    pub kind: String,
    pub detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    /// What the item replaces, in UTF-8 bytes; `None` for the word before
    /// the cursor.
    pub replace: Option<Range<usize>>,
    /// Plain text to insert.
    pub insert: String,
    pub sort_text: Option<String>,
    pub filter_text: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionList {
    pub items: Vec<CompletionItem>,
    /// The server will give a different list for a longer word.
    pub incomplete: bool,
}

impl CompletionItem {
    fn filter_key(&self) -> &str {
        self.filter_text.as_deref().unwrap_or(&self.label)
    }

    fn sort_key(&self) -> &str {
        self.sort_text.as_deref().unwrap_or(&self.label)
    }
}

/// The items matching `query` (the word typed so far), best first; ties
/// keep the server's order (`sort_text`). An empty query keeps every item
/// in the server's order.
pub fn filter<'a>(items: &'a [CompletionItem], query: &str) -> Vec<&'a CompletionItem> {
    let mut scored: Vec<(i32, &CompletionItem)> = items
        .iter()
        .filter_map(|item| Some((score_text(query, item.filter_key())?, item)))
        .collect();
    scored.sort_by(|(sa, a), (sb, b)| sb.cmp(sa).then_with(|| a.sort_key().cmp(b.sort_key())));
    scored.into_iter().map(|(_, item)| item).collect()
}

/// Removes snippet syntax from text a server sent as a snippet anyway:
/// `${1:name}` → `name`, `$1` and `$0` → nothing, `\$` → `$`.
pub(crate) fn strip_snippet(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '$' => match chars.peek() {
                Some('{') => {
                    chars.next();
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        chars.next();
                    }
                    if chars.peek() == Some(&':') {
                        chars.next();
                    }
                    // Copy the placeholder's text up to its closing brace.
                    let mut depth = 1;
                    for c in chars.by_ref() {
                        match c {
                            '{' => depth += 1,
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        if depth > 0 {
                            out.push(c);
                        }
                    }
                }
                Some(d) if d.is_ascii_digit() => {
                    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                        chars.next();
                    }
                }
                _ => out.push('$'),
            },
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, sort: &str) -> CompletionItem {
        CompletionItem {
            label: label.into(),
            kind: "fn".into(),
            detail: None,
            documentation: None,
            replace: None,
            insert: label.into(),
            sort_text: Some(sort.into()),
            filter_text: None,
        }
    }

    #[test]
    fn filters_and_ranks_locally() {
        let items = vec![
            item("refund", "2"),
            item("reference", "1"),
            item("total", "0"),
            item("ref_id", "3"),
        ];
        let names: Vec<_> = filter(&items, "ref")
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(names.len(), 3);
        assert!(!names.contains(&"total"));
        let all: Vec<_> = filter(&items, "")
            .iter()
            .map(|i| i.label.as_str())
            .collect();
        assert_eq!(all, ["total", "reference", "refund", "ref_id"]);
        assert!(filter(&items, "zzz").is_empty());
    }

    #[test]
    fn filtering_a_thousand_items_is_fast() {
        let items: Vec<_> = (0..1000)
            .map(|i| item(&format!("method_number_{i}_refund"), &format!("{i:04}")))
            .collect();
        let start = std::time::Instant::now();
        let found = filter(&items, "mnref");
        assert_eq!(found.len(), 1000);
        // SC-011: under 16 ms (generous in debug builds on CI).
        assert!(start.elapsed().as_millis() < 160, "{:?}", start.elapsed());
    }

    #[test]
    fn snippets_become_plain_text() {
        assert_eq!(
            strip_snippet("refund(${1:order}, ${2:amount})$0"),
            "refund(order, amount)"
        );
        assert_eq!(strip_snippet("vec![$1]"), "vec![]");
        assert_eq!(strip_snippet("cost \\$5"), "cost $5");
        assert_eq!(strip_snippet("a$"), "a$");
    }
}
