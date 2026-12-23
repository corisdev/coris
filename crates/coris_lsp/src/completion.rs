//! Completion items and their local filtering (research R2, data-model.md
//! `CompletionItem`, `CompletionList`).

use std::ops::Range;

use coris_workspace::palette::score_text;

use crate::change::Raw;
use crate::document::Edit;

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
    /// The text to insert; a snippet's source when `snippet` is set
    /// ([`crate::snippet::parse`]).
    pub insert: String,
    pub snippet: bool,
    /// The import it brings, or where it is from.
    pub from: Option<String>,
    pub sort_text: Option<String>,
    pub filter_text: Option<String>,
    /// What the server sent, to resolve it.
    pub raw: Raw,
}

/// What the server says of an item once it is asked for it alone (`075`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolved {
    /// Markdown.
    pub docs: Option<String>,
    pub detail: Option<String>,
    /// Edits elsewhere in the file, as an import; in text order.
    pub extra: Vec<Edit>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompletionList {
    pub items: Vec<CompletionItem>,
    /// The server will give a different list for a longer word.
    pub incomplete: bool,
    /// Who sent it, for messages.
    pub server: String,
}

impl CompletionItem {
    fn filter_key(&self) -> &str {
        self.filter_text.as_deref().unwrap_or(&self.label)
    }

    fn sort_key(&self) -> &str {
        self.sort_text.as_deref().unwrap_or(&self.label)
    }
}

/// Where in `items` those matching `query` (the word typed so far) are, best
/// first; ties keep the server's order (`sort_text`). An empty query keeps
/// every item in the server's order.
pub fn filter(items: &[CompletionItem], query: &str) -> Vec<usize> {
    let scored = items.iter().enumerate();
    let mut scored: Vec<(i32, usize)> = scored
        .filter_map(|(ix, item)| Some((score_text(query, item.filter_key())?, ix)))
        .collect();
    let key = |ix: usize| items[ix].sort_key();
    scored.sort_by(|(sa, a), (sb, b)| sb.cmp(sa).then_with(|| key(*a).cmp(key(*b))));
    scored.into_iter().map(|(_, ix)| ix).collect()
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
            snippet: false,
            from: None,
            sort_text: Some(sort.into()),
            filter_text: None,
            raw: Raw::default(),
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
            .map(|i| items[*i].label.as_str())
            .collect();
        assert_eq!(names.len(), 3);
        assert!(!names.contains(&"total"));
        let all: Vec<_> = filter(&items, "")
            .iter()
            .map(|i| items[*i].label.as_str())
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
}
