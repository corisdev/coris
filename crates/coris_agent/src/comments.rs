//! Line comments on the agent's diff (`030` User Story 2): drafts the user
//! writes on a line or a range, sent together as one ordinary message, and
//! kept greyed on their lines once sent until those lines change.
//!
//! The store is pure; the views draw it and the message is sent through
//! the session's normal send path.

use std::ops::RangeInclusive;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Which side of the diff a comment's lines are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CommentSide {
    /// Added or unchanged lines, numbered in the new text.
    New,
    /// Removed lines, numbered in the old text.
    Old,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentState {
    Draft,
    Sent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: u32,
    /// Relative to the session's working directory.
    pub path: PathBuf,
    pub side: CommentSide,
    /// 1-based, on `side`.
    pub lines: RangeInclusive<u32>,
    /// The text of those lines when the comment was written, without the
    /// last line ending; never refreshed.
    pub quote: String,
    pub text: String,
    pub state: CommentState,
}

impl Comment {
    /// "line 42", "lines 44–46", "removed line 43".
    pub fn place(&self) -> String {
        let (a, b) = (*self.lines.start(), *self.lines.end());
        let removed = if self.side == CommentSide::Old {
            "removed "
        } else {
            ""
        };
        if a == b {
            format!("{removed}line {a}")
        } else {
            format!("{removed}lines {a}–{b}")
        }
    }
}

/// A session's comments, saved with it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comments {
    next: u32,
    list: Vec<Comment>,
}

impl Comments {
    /// Adds a draft; `None` when the text is blank.
    pub fn add(
        &mut self,
        path: PathBuf,
        side: CommentSide,
        lines: RangeInclusive<u32>,
        quote: String,
        text: &str,
    ) -> Option<u32> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        self.next += 1;
        let lines = *lines.start().min(lines.end())..=*lines.start().max(lines.end());
        self.list.push(Comment {
            id: self.next,
            path,
            side,
            lines,
            quote: strip_line_end(&quote).to_owned(),
            text: text.to_owned(),
            state: CommentState::Draft,
        });
        Some(self.next)
    }

    /// Changes a draft's text; false for a sent comment or blank text.
    pub fn edit(&mut self, id: u32, text: &str) -> bool {
        let text = text.trim();
        match self.draft_mut(id) {
            Some(c) if !text.is_empty() => {
                c.text = text.to_owned();
                true
            }
            _ => false,
        }
    }

    /// Removes a draft; false for a sent comment.
    pub fn delete(&mut self, id: u32) -> bool {
        let before = self.list.len();
        self.list
            .retain(|c| c.id != id || c.state != CommentState::Draft);
        self.list.len() != before
    }

    /// Removes every draft; sent comments stay.
    pub fn discard(&mut self) {
        self.list.retain(|c| c.state != CommentState::Draft);
    }

    /// The number of drafts and of the files they are on.
    pub fn drafts(&self) -> (usize, usize) {
        let drafts: Vec<&Comment> = self.drafts_in_order();
        let mut files: Vec<&Path> = drafts.iter().map(|c| c.path.as_path()).collect();
        files.dedup();
        (drafts.len(), files.len())
    }

    pub fn get(&self, id: u32) -> Option<&Comment> {
        self.list.iter().find(|c| c.id == id)
    }

    /// The message "Send to <agent>" sends (contract
    /// `comment-message.md`); `None` without a draft.
    pub fn message(&self) -> Option<String> {
        let blocks: Vec<String> = self.drafts_in_order().into_iter().map(block).collect();
        (!blocks.is_empty()).then(|| blocks.join("\n\n"))
    }

    /// Every draft becomes sent.
    pub fn mark_sent(&mut self) {
        for c in &mut self.list {
            c.state = CommentState::Sent;
        }
    }

    /// The comments to draw on `path`: every draft, and each sent comment
    /// whose lines still read as quoted. `now(side, lines)` gives the
    /// current text of those lines without the last line ending, or
    /// `None` when they are not in the diff any more.
    pub fn shown(
        &self,
        path: &Path,
        now: impl Fn(CommentSide, &RangeInclusive<u32>) -> Option<String>,
    ) -> Vec<&Comment> {
        self.list
            .iter()
            .filter(|c| c.path == path)
            .filter(|c| {
                c.state == CommentState::Draft
                    || now(c.side, &c.lines).as_deref() == Some(c.quote.as_str())
            })
            .collect()
    }

    fn draft_mut(&mut self, id: u32) -> Option<&mut Comment> {
        self.list
            .iter_mut()
            .find(|c| c.id == id && c.state == CommentState::Draft)
    }

    fn drafts_in_order(&self) -> Vec<&Comment> {
        let mut drafts: Vec<&Comment> = self
            .list
            .iter()
            .filter(|c| c.state == CommentState::Draft)
            .collect();
        drafts.sort_by(|a, b| {
            (&a.path, a.side, a.lines.start(), a.id).cmp(&(&b.path, b.side, b.lines.start(), b.id))
        });
        drafts
    }
}

fn strip_line_end(text: &str) -> &str {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.strip_suffix('\r').unwrap_or(text)
}

/// One comment of the message: place, quoted code, text.
fn block(c: &Comment) -> String {
    let path = c
        .path
        .components()
        .filter_map(|p| match p {
            Component::Normal(s) => Some(s.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/");
    let lang = c
        .path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut longest = 0;
    let mut run = 0;
    for ch in c.quote.chars() {
        run = if ch == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(if longest >= 3 { longest + 1 } else { 3 });
    format!(
        "{path}:{}\n{fence}{lang}\n{}\n{fence}\n{}",
        c.place(),
        c.quote,
        c.text
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(c: &mut Comments, path: &str, side: CommentSide, lines: RangeInclusive<u32>) -> u32 {
        c.add(path.into(), side, lines, "code\n".into(), "Fix this")
            .unwrap()
    }

    #[test]
    fn blank_text_is_refused_and_text_is_trimmed() {
        let mut c = Comments::default();
        assert_eq!(
            c.add("a.rs".into(), CommentSide::New, 1..=1, "x".into(), " \n "),
            None
        );
        let id = c
            .add(
                "a.rs".into(),
                CommentSide::New,
                RangeInclusive::new(3, 2),
                "x\n".into(),
                "  Why?\n",
            )
            .unwrap();
        let comment = c.get(id).unwrap();
        assert_eq!(
            (comment.text.as_str(), comment.quote.as_str()),
            ("Why?", "x")
        );
        assert_eq!(comment.lines, 2..=3, "a range dragged upwards is ordered");
        assert!(!c.edit(id, "  "));
        assert!(c.edit(id, "Why not?"));
        assert_eq!(c.get(id).unwrap().text, "Why not?");
    }

    #[test]
    fn sent_comments_cannot_be_edited_deleted_or_discarded() {
        let mut c = Comments::default();
        let sent = add(&mut c, "a.rs", CommentSide::New, 1..=1);
        c.mark_sent();
        let draft = add(&mut c, "b.rs", CommentSide::New, 2..=2);
        assert!(!c.edit(sent, "x"));
        assert!(!c.delete(sent));
        assert_eq!(c.drafts(), (1, 1));
        c.discard();
        assert_eq!(c.drafts(), (0, 0));
        assert!(c.get(sent).is_some());
        assert!(c.get(draft).is_none());
        let again = add(&mut c, "b.rs", CommentSide::New, 2..=2);
        assert!(c.delete(again));
    }

    #[test]
    fn drafts_count_comments_and_files() {
        let mut c = Comments::default();
        add(&mut c, "a.rs", CommentSide::New, 1..=1);
        add(&mut c, "b.rs", CommentSide::New, 1..=1);
        add(&mut c, "a.rs", CommentSide::Old, 4..=4);
        assert_eq!(c.drafts(), (3, 2));
    }

    #[test]
    fn a_sent_comment_shows_until_its_lines_change() {
        let mut c = Comments::default();
        let id = add(&mut c, "a.rs", CommentSide::New, 4..=5);
        let now = |text: Option<&'static str>| {
            move |_: CommentSide, _: &RangeInclusive<u32>| text.map(str::to_owned)
        };
        // A draft shows even after its lines changed: it keeps its quote.
        assert_eq!(c.shown(Path::new("a.rs"), now(Some("other"))).len(), 1);
        assert_eq!(c.shown(Path::new("b.rs"), now(Some("code"))).len(), 0);
        c.mark_sent();
        assert_eq!(c.shown(Path::new("a.rs"), now(Some("code")))[0].id, id);
        assert!(c.shown(Path::new("a.rs"), now(Some("changed"))).is_empty());
        assert!(c.shown(Path::new("a.rs"), now(None)).is_empty());
    }

    #[test]
    fn places_name_lines_ranges_and_removed_lines() {
        let mut c = Comments::default();
        let place = |c: &mut Comments, side, lines| {
            let id = add(c, "a.rs", side, lines);
            c.get(id).unwrap().place()
        };
        assert_eq!(place(&mut c, CommentSide::New, 42..=42), "line 42");
        assert_eq!(place(&mut c, CommentSide::New, 44..=46), "lines 44–46");
        assert_eq!(place(&mut c, CommentSide::Old, 43..=43), "removed line 43");
        assert_eq!(place(&mut c, CommentSide::Old, 3..=4), "removed lines 3–4");
    }

    /// The contract's example, exactly.
    #[test]
    fn the_message_matches_the_contract_example() {
        let mut c = Comments::default();
        c.add(
            "src/orders.rs".into(),
            CommentSide::New,
            44..=46,
            "if total > LIMIT {\n    return Err(Error::Limit);\n}\n".into(),
            "Return the limit in the error so the caller can show it.",
        );
        c.add(
            "src/orders.rs".into(),
            CommentSide::New,
            42..=42,
            "let total = items.iter().map(|i| i.price).sum();".into(),
            "Use checked_add here; prices can overflow.",
        );
        let expected = "src/orders.rs:line 42\n```rs\nlet total = items.iter().map(|i| i.price).sum();\n```\nUse checked_add here; prices can overflow.\n\nsrc/orders.rs:lines 44–46\n```rs\nif total > LIMIT {\n    return Err(Error::Limit);\n}\n```\nReturn the limit in the error so the caller can show it.";
        assert_eq!(c.message().as_deref(), Some(expected));
    }

    #[test]
    fn the_message_orders_files_sides_and_lines_and_lengthens_fences() {
        let mut c = Comments::default();
        assert_eq!(c.message(), None);
        let mut put = |path: &str, side, lines: RangeInclusive<u32>, quote: &str, text: &str| {
            c.add(path.into(), side, lines, quote.into(), text).unwrap();
        };
        put("src/b.rs", CommentSide::New, 1..=1, "b", "four");
        put("Makefile", CommentSide::New, 9..=9, "all:", "one");
        put("src/a.rs", CommentSide::Old, 2..=2, "gone", "three");
        put("src/a.rs", CommentSide::New, 7..=7, "x ```` y", "two");
        put("src/b.rs", CommentSide::New, 5..=5, "b5", "five");
        let message = c.message().unwrap();
        let texts: Vec<&str> = message
            .split("\n\n")
            .map(|b| b.lines().last().unwrap())
            .collect();
        assert_eq!(texts, ["one", "two", "three", "four", "five"]);
        assert!(message.starts_with("Makefile:line 9\n```\nall:\n```\none"));
        assert!(message.contains("src/a.rs:line 7\n`````rs\nx ```` y\n`````\ntwo"));
        assert!(message.contains("src/a.rs:removed line 2\n```rs\ngone\n```\nthree"));
        // Five comments: one message naming each (SC-005).
        assert_eq!(c.drafts(), (5, 3));
        c.mark_sent();
        assert_eq!(c.message(), None);
    }

    #[test]
    fn comments_round_trip_through_json() {
        let mut c = Comments::default();
        add(&mut c, "a.rs", CommentSide::New, 1..=3);
        c.mark_sent();
        add(&mut c, "a.rs", CommentSide::Old, 2..=2);
        let back: Comments = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }
}
