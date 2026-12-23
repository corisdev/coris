//! A plan in parts: what a comment is on, what the comparison compares and
//! where a long plan is cut. The parser and its options are the text
//! component's, so a part is what the user sees (research R7).

use std::ops::Range;
use std::panic::catch_unwind;

use markdown::ParseOptions;
use markdown::mdast::{ListItem, Node};

use super::wrapped;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Heading,
    Paragraph,
    /// A list item without the lists nested in it.
    Item,
    Code,
    /// A table, a quote, a rule.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    /// Bytes in the text it was read from.
    pub range: Range<usize>,
    /// Its Markdown without the list marker and the indent.
    pub source: String,
    /// List nesting; 0 outside a list.
    pub depth: u8,
    /// "2." or "•"; none for what follows a nested list.
    pub marker: Option<String>,
}

/// The parts of a Markdown text, in order.
pub fn parts(text: &str) -> Vec<Part> {
    let mut out = Vec::new();
    match parse(text) {
        Some(Node::Root(root)) => {
            for node in &root.children {
                block(text, node, &mut out);
            }
        }
        _ if text.trim().is_empty() => {}
        _ => out.push(Part {
            kind: PartKind::Paragraph,
            range: 0..text.len(),
            source: text.to_owned(),
            depth: 0,
            marker: None,
        }),
    }
    out
}

/// `None` when the parser fails; it is known to panic on some inputs.
fn parse(text: &str) -> Option<Node> {
    catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm()).ok())
        .ok()
        .flatten()
}

fn span(node: &Node) -> Option<Range<usize>> {
    node.position().map(|p| p.start.offset..p.end.offset)
}

fn block(text: &str, node: &Node, out: &mut Vec<Part>) {
    let kind = match node {
        Node::List(_) => return list(text, node, 1, out),
        Node::Definition(_) => return,
        Node::Heading(_) => PartKind::Heading,
        Node::Paragraph(_) => PartKind::Paragraph,
        Node::Code(_) => PartKind::Code,
        _ => PartKind::Other,
    };
    if let Some(range) = span(node)
        && let Some(source) = text.get(range.clone())
    {
        out.push(Part {
            kind,
            source: source.to_owned(),
            range,
            depth: 0,
            marker: None,
        });
    }
}

fn list(text: &str, node: &Node, depth: u8, out: &mut Vec<Part>) {
    let Node::List(list) = node else {
        return;
    };
    let mut number = list.start.unwrap_or(1);
    for child in &list.children {
        let Node::ListItem(it) = child else {
            continue;
        };
        let marker = match it.checked {
            _ if list.ordered => format!("{number}."),
            Some(true) => "☑".into(),
            Some(false) => "☐".into(),
            None => "•".into(),
        };
        number = number.saturating_add(1);
        item(text, it, depth, marker, out);
    }
}

/// The item's own content, in one part up to each nested list.
fn item(text: &str, it: &ListItem, depth: u8, marker: String, out: &mut Vec<Part>) {
    let mut marker = Some(marker);
    for run in it
        .children
        .chunk_by(|a, b| matches!(a, Node::List(_)) == matches!(b, Node::List(_)))
    {
        if matches!(run[0], Node::List(_)) {
            for nested in run {
                list(text, nested, depth.saturating_add(1), out);
            }
            continue;
        }
        let (Some(first), Some(last)) = (run[0].position(), run.last().and_then(span)) else {
            continue;
        };
        let range = first.start.offset..last.end;
        let Some(source) = text.get(range.clone()) else {
            continue;
        };
        out.push(Part {
            kind: PartKind::Item,
            source: dedent(source, first.start.column.saturating_sub(1)),
            range,
            depth,
            marker: marker.take(),
        });
    }
}

/// The lines after the first without up to `indent` leading spaces.
fn dedent(source: &str, indent: usize) -> String {
    let mut out = String::with_capacity(source.len());
    for (i, line) in source.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let spaces = line.len() - line.trim_start_matches(' ').len();
        out.push_str(&line[if i > 0 { spaces.min(indent) } else { 0 }..]);
    }
    out
}

/// The text and end of the heading `text` starts with. Only the first block
/// is parsed, so it is cheap for a long plan.
pub(super) fn leading_heading(text: &str) -> Option<(String, usize)> {
    let start = text.len() - text.trim_start_matches(['\n', '\r']).len();
    let mut end = text.len();
    let mut at = start;
    // A heading is one line, or a few with an underline.
    for line in text[start..].split_inclusive('\n').take(4) {
        if line.trim().is_empty() {
            end = at;
            break;
        }
        at += line.len();
        end = at;
        if line.trim_start().starts_with('#') {
            break;
        }
    }
    let Some(Node::Root(root)) = parse(&text[start..end]) else {
        return None;
    };
    let heading = root.children.first()?;
    if !matches!(heading, Node::Heading(_)) {
        return None;
    }
    let mut words = String::new();
    plain(heading, &mut words);
    let title = words.split_whitespace().collect::<Vec<_>>().join(" ");
    Some((title, start + span(heading)?.end))
}

/// The words of the first `chars` characters of a Markdown text on one line,
/// without its marks.
pub fn plain_head(text: &str, chars: usize) -> String {
    let end = text
        .char_indices()
        .nth(chars)
        .map_or(text.len(), |(i, _)| i);
    let mut words = String::new();
    match parse(&text[..end]) {
        Some(root) => plain(&root, &mut words),
        None => words.push_str(&text[..end]),
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain(node: &Node, out: &mut String) {
    match node {
        Node::Text(t) => out.push_str(&t.value),
        Node::Code(c) => {
            out.push_str(&c.value);
            out.push(' ');
        }
        Node::InlineCode(c) => out.push_str(&c.value),
        Node::Break(_) => out.push(' '),
        _ => {
            for child in node.children().into_iter().flatten() {
                plain(child, out);
            }
            if matches!(
                node,
                Node::Heading(_) | Node::Paragraph(_) | Node::TableCell(_)
            ) {
                out.push(' ');
            }
        }
    }
}

/// About how many lines the parts take, drawn `columns` characters wide.
pub fn drawn_lines(parts: &[Part], columns: usize) -> usize {
    parts.iter().map(|p| lines(p, columns)).sum()
}

fn lines(part: &Part, columns: usize) -> usize {
    let columns = columns.saturating_sub(usize::from(part.depth) * 3).max(20);
    match part.kind {
        PartKind::Code => {
            let fences = if part.source.starts_with(['`', '~']) {
                2
            } else {
                0
            };
            part.source.lines().count().saturating_sub(fences).max(1)
        }
        PartKind::Other => part.source.lines().map(|l| wrapped(l, columns)).sum(),
        // A line break inside a paragraph is a space.
        _ => part
            .source
            .split("\n\n")
            .map(|p| wrapped(&p.replace('\n', " "), columns))
            .sum(),
    }
}

/// The beginning of `text` that fills `lines` lines: whole parts, but only
/// that many source lines of the last one.
pub fn head<'a>(text: &'a str, parts: &[Part], columns: usize, lines: usize) -> &'a str {
    let mut drawn = 0;
    for part in parts {
        drawn += self::lines(part, columns);
        if drawn >= lines {
            let from = part.range.start;
            let length: usize = text[from..part.range.end]
                .split_inclusive('\n')
                .take(lines + 2)
                .map(str::len)
                .sum();
            return &text[..from + length];
        }
    }
    text
}
