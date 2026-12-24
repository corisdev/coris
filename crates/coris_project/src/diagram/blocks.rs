//! The Mermaid blocks of a Markdown text.

use std::ops::Range;
use std::panic::catch_unwind;

use markdown::ParseOptions;
use markdown::mdast::Node;

use super::is_mermaid;

/// A Mermaid block in a Markdown text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// From 0, among the Mermaid blocks of the text.
    pub index: usize,
    /// Bytes in the text, fences included.
    pub range: Range<usize>,
    /// Without the fences.
    pub source: String,
    /// Its closing fence is there.
    pub closed: bool,
}

/// The Mermaid blocks of a text, in order. The parser and its options are the
/// text component's, so these are the blocks the user sees.
pub fn blocks(text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    // The parser is known to panic on some inputs.
    let root = catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm()).ok());
    if let Ok(Some(root)) = root {
        collect(text, &root, &mut found);
    }
    found
}

fn collect(text: &str, node: &Node, found: &mut Vec<Block>) {
    if let Node::Code(code) = node
        && code.lang.as_deref().is_some_and(is_mermaid)
        && let Some(position) = &code.position
    {
        let range = position.start.offset..position.end.offset;
        found.push(Block {
            index: found.len(),
            closed: text.get(range.clone()).is_some_and(is_closed),
            range,
            source: code.value.clone(),
        });
    }
    for child in node.children().into_iter().flatten() {
        collect(text, child, found);
    }
}

/// Whether a fenced block, as written with its fences, has its closing one.
pub fn is_closed(block: &str) -> bool {
    let block = block.trim_start();
    let Some(mark) = block.chars().next().filter(|c| matches!(c, '`' | '~')) else {
        return false;
    };
    let opening = block.chars().take_while(|c| *c == mark).count();
    let mut lines = block.lines();
    lines.next();
    let Some(last) = lines.next_back() else {
        return false;
    };
    // In a quote the marks of the quote come first.
    let last = last
        .trim_start_matches(|c: char| c.is_whitespace() || c == '>')
        .trim_end();
    opening >= 3 && last.chars().count() >= opening && last.chars().all(|c| c == mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(text: &str) -> Block {
        let mut all = blocks(text);
        assert_eq!(all.len(), 1, "{text:?}: {all:?}");
        all.remove(0)
    }

    #[test]
    fn fences_of_backticks_and_tildes() {
        for text in [
            "```mermaid\ngraph TD\n  A\n```",
            "~~~mermaid\ngraph TD\n  A\n~~~",
            "````mermaid\ngraph TD\n  A\n`````",
            "```Mermaid\ngraph TD\n  A\n```\n",
            "```mermaid title=x\ngraph TD\n  A\n```",
        ] {
            let block = one(text);
            assert!(block.closed, "{text:?}");
            assert_eq!(block.source, "graph TD\n  A");
            assert_eq!(&text[block.range], text.trim_end());
        }
    }

    #[test]
    fn a_fence_still_open() {
        for text in [
            "```mermaid",
            "```mermaid\n",
            "```mermaid\ngraph TD",
            "```mermaid\ngraph TD\n``",
            "````mermaid\ngraph TD\n```",
            "```mermaid\ngraph TD\n~~~",
        ] {
            assert!(!one(text).closed, "{text:?}");
        }
        assert!(one("```mermaid\n```").closed);
    }

    #[test]
    fn in_a_list_and_in_a_quote() {
        let list = one("- see\n\n  ```mermaid\n  graph TD\n    A\n  ```\n\n- next");
        assert!(list.closed);
        assert_eq!(list.source, "graph TD\n  A");
        let quote = one("> ```mermaid\n> graph TD\n>   A\n> ```\n\nafter");
        assert!(quote.closed);
        assert_eq!(quote.source, "graph TD\n  A");
        assert!(!one("> ```mermaid\n> graph TD").closed);
    }

    #[test]
    fn only_mermaid_blocks_count() {
        let text =
            "a\n\n```mermaid\none\n```\n\n```rust\nfn main() {}\n```\n\n```mermaid\ntwo\n```\n";
        let all = blocks(text);
        assert_eq!(all.len(), 2);
        assert_eq!((all[1].index, all[1].source.as_str()), (1, "two"));
        assert_eq!(&text[all[1].range.clone()], "```mermaid\ntwo\n```");
        assert!(blocks("```\nmermaid\n```\n\n    mermaid\n\n`mermaid`").is_empty());
        assert!(blocks("").is_empty());
    }

    #[test]
    fn windows_line_ends() {
        let block = one("```mermaid\r\ngraph TD\r\n  A\r\n```\r\nafter");
        assert!(block.closed);
        assert_eq!(block.source.replace('\r', ""), "graph TD\n  A");
    }
}
