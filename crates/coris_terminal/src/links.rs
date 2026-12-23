//! Links in the output (`specs/071-terminal-links-find-split`, R2 to R4):
//! what the text at a cell may name, read from the screen only, and which of
//! those names is a web address or exists on disk.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Hyperlink;
use regex::{Captures, Regex};

use crate::Point;
use crate::text::{self, Span};

/// A longer address is no link: the tooltip could not show it.
const MAX_ADDRESS: usize = 2000;
/// Characters that end a name or an address: quotes, and the lines programs
/// draw boxes with.
const ENDS: &str = r#"\s"'`<>|\x{201c}\x{201d}\x{2018}\x{2019}\x{ab}\x{bb}\x{2500}-\x{259f}"#;

static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)https?://[^{ENDS}]+")).expect("a valid pattern"));
static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("[^{ENDS}]+")).expect("a valid pattern"));
static QUOTED: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    ["\"([^\"]+)\"", "'([^']+)'", "`([^`]+)`"].map(|p| Regex::new(p).expect("a valid pattern"))
});
/// `"path", line 42`, as Python and others print it.
static LINE_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""([^"]+)", line (\d+)"#).expect("a valid pattern"));
/// A path, then `:42`, `:42:5`, `(42)`, `(42,5)` or `#L42`.
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(.+?)(?::(\d+)\b(?::(\d+)\b)?|\((\d+)(?:,(\d+))?\)|#L(\d+)\b)")
        .expect("a valid pattern")
});

/// What a stretch of text names; not checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Named {
    Web(String),
    Path {
        path: String,
        /// From 1.
        line: Option<u32>,
        column: Option<u32>,
    },
}

/// A reading of the text at one cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The cells of the name and its position, a span for each row.
    pub spans: Vec<Span>,
    /// What those cells say.
    pub text: String,
    pub names: Named,
}

/// Where a relative path is looked for, in this order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// The folder the shell is in.
    pub now: Option<PathBuf>,
    /// The folder the terminal started in.
    pub start: Option<PathBuf>,
    /// The workspace's folders.
    pub folders: Vec<PathBuf>,
    pub home: Option<PathBuf>,
}

/// What a click opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    Web(String),
    File {
        path: PathBuf,
        line: Option<u32>,
        column: Option<u32>,
    },
    Folder(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub candidate: Candidate,
    pub target: LinkTarget,
}

impl LinkTarget {
    /// The address, or the full path with its position.
    pub fn label(&self) -> String {
        match self {
            Self::Web(address) => address.clone(),
            Self::File { path, line, column } => {
                let mut label = path.display().to_string();
                for n in [*line, column.filter(|_| line.is_some())]
                    .into_iter()
                    .flatten()
                {
                    label.push_str(&format!(":{n}"));
                }
                label
            }
            Self::Folder(path) => path.display().to_string(),
        }
    }

    /// Whether it can still be opened: a file may be gone since it was found.
    pub fn still_there(&self) -> bool {
        match self {
            Self::Web(_) => true,
            Self::File { path, .. } => path.is_file(),
            Self::Folder(path) => path.is_dir(),
        }
    }
}

/// A name in a line: the bytes it takes there, with its position.
type Reading = (Range<usize>, Named);

/// What the text at `at` may name, best first.
pub(crate) fn candidates<T: EventListener>(term: &Term<T>, at: Point) -> Vec<Candidate> {
    let grid = term.grid();
    let offset = grid.display_offset() as i32;
    let (line, col) = (Line(at.row - offset), usize::from(at.col));
    if line < grid.topmost_line() || line > grid.bottommost_line() || col >= grid.columns() {
        return Vec::new();
    }
    let in_view = |mut spans: Vec<Span>| {
        spans.iter_mut().for_each(|s| s.row += offset);
        spans
    };
    if let Some(link) = grid[line][Column(col)].hyperlink() {
        let (spans, text) = marked_cells(term, line, &link);
        let spans = in_view(spans);
        return marked(link.uri())
            .into_iter()
            .map(|names| Candidate {
                spans: spans.clone(),
                text: text.clone(),
                names,
            })
            .collect();
    }
    let printed = text::line_at(grid, line);
    let Some(byte) = text::byte_at(grid, &printed, line, col) else {
        return Vec::new();
    };
    readings(&printed.text, byte.start)
        .into_iter()
        .map(|(range, names)| Candidate {
            spans: in_view(text::spans(grid, &printed, &range)),
            text: printed.text[range].to_owned(),
            names,
        })
        .collect()
}

/// The cells around row `at` that carry the same mark, and their text.
fn marked_cells<T: EventListener>(
    term: &Term<T>,
    at: Line,
    link: &Hyperlink,
) -> (Vec<Span>, String) {
    let grid = term.grid();
    let row = |line: Line| {
        let mut spans: Vec<Span> = Vec::new();
        let mut text = String::new();
        for col in 0..grid.columns() {
            let cell = &grid[line][Column(col)];
            if cell.hyperlink().as_ref() != Some(link) {
                continue;
            }
            text.push(cell.c);
            let col = col as u16;
            match spans.last_mut().filter(|s| s.cols.end == col) {
                Some(span) => span.cols.end += 1,
                None => spans.push(Span {
                    row: line.0,
                    cols: col..col + 1,
                }),
            }
        }
        (!spans.is_empty()).then_some((spans, text))
    };
    let top = grid.topmost_line().max(at - text::MAX_ROWS);
    let bottom = grid.bottommost_line().min(at + text::MAX_ROWS);
    let mut rows: Vec<_> = (top.0..at.0).rev().map_while(|l| row(Line(l))).collect();
    rows.reverse();
    rows.extend((at.0..=bottom.0).map_while(|l| row(Line(l))));
    let (spans, texts): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    (spans.concat(), texts.concat())
}

/// What the target of a marked link names: a web address or a `file://`.
fn marked(uri: &str) -> Vec<Named> {
    if let Some(address) = address(uri) {
        return vec![Named::Web(address)];
    }
    let Some(rest) = strip_scheme(uri, "file://") else {
        return Vec::new();
    };
    // The host is this machine's name, or left out.
    let Some(rest) = rest.find('/').map(|at| &rest[at..]) else {
        return Vec::new();
    };
    let (path, fragment) = rest.split_once('#').unwrap_or((rest, ""));
    let Some(path) = decode(path) else {
        return Vec::new();
    };
    let line = fragment
        .strip_prefix('L')
        .and_then(|n| n.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(number);
    let mut out = vec![Named::Path {
        path: path.clone(),
        line,
        column: None,
    }];
    if line.is_none() {
        out.extend(PLACE.captures(&path).map(|c| placed(&c).1));
    }
    out.retain(is_plain);
    out
}

fn strip_scheme<'a>(text: &'a str, scheme: &str) -> Option<&'a str> {
    let head = text.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme)
        .then(|| &text[scheme.len()..])
}

/// `%20` and the like decoded; `None` when the result is not text.
fn decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let hex = [bytes.next()?, bytes.next()?].map(|h| char::from(h).to_digit(16));
            out.push((hex[0]? * 16 + hex[1]?) as u8);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

/// A character that is not seen, or that turns the text around it: a name
/// with one would not read as what it opens (R3).
fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn is_plain(names: &Named) -> bool {
    let (Named::Web(text) | Named::Path { path: text, .. }) = names;
    !text.chars().any(is_hidden)
}

/// `text` when it is an address the browser may be given.
fn address(text: &str) -> Option<String> {
    let rest = strip_scheme(text, "http://").or_else(|| strip_scheme(text, "https://"))?;
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    let good = !host.is_empty()
        && text.chars().count() <= MAX_ADDRESS
        && !text.chars().any(|c| is_hidden(c) || c.is_whitespace());
    good.then(|| text.to_owned())
}

/// What the character of `text` that starts at `at` may be part of.
fn readings(text: &str, at: usize) -> Vec<Reading> {
    let mut out: Vec<Reading> = Vec::new();
    for m in ADDRESS.find_iter(text) {
        let end = m.start() + trimmed(m.as_str()).len();
        if (m.start()..m.end()).contains(&at) {
            // Nothing else is read in an address, nor in what trails it.
            return address(&text[m.start()..end])
                .filter(|_| at < end)
                .map(|a| (m.start()..end, Named::Web(a)))
                .into_iter()
                .collect();
        }
    }
    for c in LINE_AFTER.captures_iter(text) {
        let (Some(path), Some(line)) = (c.get(1), c.get(2)) else {
            continue;
        };
        out.push((
            path.start()..line.end(),
            Named::Path {
                path: path.as_str().to_owned(),
                line: number(line.as_str()),
                column: None,
            },
        ));
    }
    for quoted in QUOTED.iter() {
        for m in quoted.captures_iter(text).filter_map(|c| c.get(1)) {
            if m.range().contains(&at) {
                paths(m.as_str(), m.start(), &mut out);
            }
        }
    }
    if let Some(word) = WORD.find_iter(text).find(|m| m.range().contains(&at)) {
        for start in starts(word.as_str(), at - word.start()) {
            paths(&word.as_str()[start..], word.start() + start, &mut out);
        }
    }
    let mut seen = Vec::new();
    out.retain(|reading| {
        let good = reading.0.contains(&at) && is_plain(&reading.1) && !seen.contains(reading);
        if good {
            seen.push(reading.clone());
        }
        good
    });
    out
}

/// Where a path may start in `word`, for the character at `at`: at its
/// start, or after what may stand before a path.
fn starts(word: &str, at: usize) -> Vec<usize> {
    let mut out = vec![0];
    if let Some(scheme) = word.find("file://") {
        out.push(scheme + "file://".len());
    }
    let before = word[..at]
        .char_indices()
        .filter(|(_, c)| "([{=,:*".contains(*c));
    out.extend(before.map(|(i, c)| i + c.len_utf8()));
    let opening = word.len() - word.trim_start_matches(['(', '[', '{', '*']).len();
    out.push(opening);
    out.retain(|s| *s <= at);
    out.sort_unstable();
    out.dedup();
    out
}

/// The readings of `text` as a path that starts at its start: with a
/// position, then alone, then without what may follow a path.
fn paths(text: &str, start: usize, out: &mut Vec<Reading>) {
    if let Some(c) = PLACE.captures(text) {
        let (len, names) = placed(&c);
        out.push((start..start + len, names));
    }
    let short = trimmed(text);
    let mut alone = vec![text, short];
    for end in ["::", ":"] {
        alone.extend(text.split_once(end).map(|(path, _)| path));
    }
    for path in alone {
        // Dots and slashes alone name no place worth going to.
        if path.chars().all(|c| matches!(c, '.' | '/')) {
            continue;
        }
        out.push((
            start..start + path.len(),
            Named::Path {
                path: path.to_owned(),
                line: None,
                column: None,
            },
        ));
    }
}

/// The length and the place of a match of [`PLACE`].
fn placed(c: &Captures<'_>) -> (usize, Named) {
    let get = |ix: usize| c.get(ix).and_then(|m| number(m.as_str()));
    let names = Named::Path {
        path: c[1].to_owned(),
        line: get(2).or_else(|| get(4)).or_else(|| get(6)),
        column: get(3).or_else(|| get(5)),
    };
    (c[0].len(), names)
}

/// A number too large counts as the largest.
fn number(digits: &str) -> Option<u32> {
    (!digits.is_empty()).then(|| digits.parse().unwrap_or(u32::MAX))
}

/// `text` without the punctuation of the sentence around it. A closing
/// bracket stays when it was opened in `text`.
fn trimmed(text: &str) -> &str {
    let mut text = text;
    while let Some(last) = text.chars().next_back() {
        let open = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '*' => None,
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => break,
        };
        if let Some(open) = open
            && text.matches(open).count() >= text.matches(last).count()
        {
            break;
        }
        text = &text[..text.len() - last.len_utf8()];
    }
    text
}

/// The first candidate that is a web address or exists. Reads the disk: not
/// for the interface's thread.
pub fn resolve(candidates: &[Candidate], places: &Places) -> Option<Link> {
    let dirs: Vec<&PathBuf> = places
        .now
        .iter()
        .chain(&places.start)
        .chain(&places.folders)
        .collect();
    let link = |candidate: &Candidate, target| Link {
        candidate: candidate.clone(),
        target,
    };
    if let Some(web) = candidates.first()
        && let Named::Web(address) = &web.names
    {
        return Some(link(web, LinkTarget::Web(address.clone())));
    }
    // `a/` and `b/`, as git prints them, only when nothing has the name.
    for in_diff in [false, true] {
        let named = |candidate: &Candidate, dir: Option<&Path>| {
            let Named::Path { path, line, column } = &candidate.names else {
                return None;
            };
            let bare = line.is_none() && !path.contains(['/', '.']);
            let path = if in_diff {
                path.strip_prefix("a/")
                    .or_else(|| path.strip_prefix("b/"))?
            } else {
                path
            };
            let full = match (path.strip_prefix("~/"), dir) {
                (Some(rest), None) => places.home.as_ref()?.join(rest),
                (None, None) if Path::new(path).is_absolute() => PathBuf::from(path),
                (None, Some(dir)) if !Path::new(path).is_absolute() => dir.join(path),
                _ => return None,
            };
            let target = existing(&full, &places.folders, *line, *column)?;
            let folder = matches!(target, LinkTarget::Folder(_));
            // A word of the text is not a link for naming a folder.
            (!(bare && folder)).then(|| link(candidate, target))
        };
        let dirs = dirs.iter().map(|dir| Some(dir.as_path()));
        for dir in std::iter::once(None).chain(dirs) {
            if let Some(found) = candidates.iter().find_map(|c| named(c, dir)) {
                return Some(found);
            }
        }
    }
    None
}

fn existing(
    path: &Path,
    folders: &[PathBuf],
    line: Option<u32>,
    column: Option<u32>,
) -> Option<LinkTarget> {
    let meta = std::fs::metadata(path).ok()?;
    let path = in_workspace(path, folders);
    if meta.is_file() {
        return Some(LinkTarget::File { path, line, column });
    }
    // Neither a device nor a pipe; a folder only where the Explorer shows it.
    let inside = folders.iter().any(|f| path.starts_with(f));
    (meta.is_dir() && inside).then_some(LinkTarget::Folder(path))
}

/// `path` as the workspace writes it: a shell's folder comes with symbolic
/// links resolved, and one file must not open in two tabs (R4).
fn in_workspace(path: &Path, folders: &[PathBuf]) -> PathBuf {
    // Also drops `.` and doubled slashes.
    let plain: PathBuf = path.components().collect();
    let up = plain.components().any(|c| c == Component::ParentDir);
    if !up && folders.iter().any(|f| plain.starts_with(f)) {
        return plain;
    }
    let real = match (plain.parent(), plain.file_name()) {
        (Some(parent), Some(name)) => parent.canonicalize().map(|p| p.join(name)),
        _ => plain.canonicalize(),
    };
    let Ok(real) = real else { return plain };
    // The innermost folder, as the Explorer picks it.
    let inside = folders
        .iter()
        .filter_map(|f| {
            let rest = real.strip_prefix(f.canonicalize().ok()?).ok()?;
            Some((rest.components().count(), f.join(rest)))
        })
        .min_by_key(|(depth, _)| *depth);
    match inside {
        Some((_, path)) => path.components().collect(),
        None if up => real,
        None => plain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::term;

    fn at(text: &str, needle: &str) -> Vec<Reading> {
        readings(text, text.find(needle).unwrap())
    }

    /// The best reading at `needle`: the text it covers, the path, line and
    /// column.
    fn first(text: &str, needle: &str) -> (String, String, Option<u32>, Option<u32>) {
        let all = at(text, needle);
        let (range, names) = all.first().expect("a reading").clone();
        match names {
            Named::Path { path, line, column } => (text[range].to_owned(), path, line, column),
            Named::Web(address) => (text[range].to_owned(), address, None, None),
        }
    }

    /// Some reading at `needle` is `path` at `line` and `column`.
    fn reads(text: &str, needle: &str, path: &str, line: Option<u32>, column: Option<u32>) -> bool {
        let names = Named::Path {
            path: path.into(),
            line,
            column,
        };
        at(text, needle).iter().any(|(_, n)| *n == names)
    }

    #[test]
    fn positions_are_read_in_every_form() {
        let place = |text: &str, covers: &str, path: &str, line, column| {
            assert_eq!(
                first(text, path),
                (covers.to_owned(), path.to_owned(), line, column),
                "{text}"
            );
        };
        place("src/a.rs:42", "src/a.rs:42", "src/a.rs", Some(42), None);
        place(
            "src/a.rs:42:5",
            "src/a.rs:42:5",
            "src/a.rs",
            Some(42),
            Some(5),
        );
        place(
            "src/a.rs:42:text",
            "src/a.rs:42",
            "src/a.rs",
            Some(42),
            None,
        );
        place(
            "src/a.rs:42:5: error",
            "src/a.rs:42:5",
            "src/a.rs",
            Some(42),
            Some(5),
        );
        place(
            "src/a.ts(42,5): error",
            "src/a.ts(42,5)",
            "src/a.ts",
            Some(42),
            Some(5),
        );
        place("src/a.ts(42)", "src/a.ts(42)", "src/a.ts", Some(42), None);
        place(
            "src/a.rs#L42-L50",
            "src/a.rs#L42",
            "src/a.rs",
            Some(42),
            None,
        );
        place(
            "  File \"src/a.py\", line 42, in f",
            "src/a.py\", line 42",
            "src/a.py",
            Some(42),
            None,
        );
        place(
            "a.rs:99999999999",
            "a.rs:99999999999",
            "a.rs",
            Some(u32::MAX),
            None,
        );
    }

    #[test]
    fn what_surrounds_a_path_is_left_out() {
        for text in [
            "(see src/a.rs:42).",
            "[src/a.rs:42]",
            "`src/a.rs:42`",
            "at=src/a.rs:42,",
            "f(src/a.rs:42)",
            "file://src/a.rs:42",
        ] {
            assert!(reads(text, "a.rs", "src/a.rs", Some(42), None), "{text}");
        }
        for text in [
            "src/a.rs.",
            "\"src/a.rs\"",
            "src/a.rs::test_x",
            "src/a.rs:let x",
        ] {
            assert!(reads(text, "a.rs", "src/a.rs", None, None), "{text}");
        }
        assert!(reads(
            "app/[id]/(g)/page.tsx",
            "page",
            "app/[id]/(g)/page.tsx",
            None,
            None
        ));
        assert!(reads(
            "in 'a b/c d.txt' x",
            "b/c",
            "a b/c d.txt",
            None,
            None
        ));
    }

    #[test]
    fn only_what_covers_the_cell_counts() {
        assert!(
            at("src/a.rs:42:let x", "let")
                .iter()
                .all(|(_, n)| { !matches!(n, Named::Path { line: Some(_), .. }) })
        );
        assert!(at("ok ... / ../", "...").is_empty());
        assert!(at("ok ... / ../", "/").is_empty());
        assert!(
            at("a.rs, b.rs", ", ").is_empty() || !reads("a.rs, b.rs", ", ", "a.rs", None, None)
        );
    }

    #[test]
    fn addresses_end_where_the_sentence_goes_on() {
        let web = |text: &str, address: &str| assert_eq!(first(text, "http").1, address, "{text}");
        web("see https://x.dev/a_(b).", "https://x.dev/a_(b)");
        web("(https://x.dev/a_(b)).", "https://x.dev/a_(b)");
        web("\"http://localhost:3000/\"", "http://localhost:3000/");
        web(
            "https://u:p@x.dev/?q=1#top, and",
            "https://u:p@x.dev/?q=1#top",
        );
        web("\u{2502}https://x.dev\u{2502}", "https://x.dev");
        assert!(
            at("https://", "https")
                .iter()
                .all(|(_, n)| matches!(n, Named::Path { .. }))
        );
        assert!(at("https://x.dev.", ".").len() == 1);
    }

    #[test]
    fn refused_targets_are_no_candidates() {
        for uri in [
            "ftp://x.dev/a",
            "javascript:alert(1)",
            "vscode://file/a",
            "https:///a",
            "https://user@/a",
            "https://x.dev/\u{202e}moc.live",
            "https://x.dev/\u{7}",
            "file://host",
            "file:///a%0ab",
            "file:///a%zz",
        ] {
            assert_eq!(marked(uri), [], "{uri}");
        }
        assert_eq!(marked(&format!("https://x.dev/{}", "a".repeat(2000))), []);
        assert!(at("https://x.dev/a\u{202e}b", "https").is_empty());
        assert!(
            at("src/a\u{202e}b.rs", "src")
                .iter()
                .all(|(r, _)| r.end <= 5)
        );
    }

    #[test]
    fn marked_files_are_decoded() {
        let path = |path: &str, line| Named::Path {
            path: path.into(),
            line,
            column: None,
        };
        assert_eq!(
            marked("file://my-mac/a%20b/c.rs#L42"),
            [path("/a b/c.rs", Some(42))]
        );
        assert_eq!(marked("FILE:///x"), [path("/x", None)]);
        assert_eq!(
            marked("file:///x.rs:7"),
            [path("/x.rs:7", None), path("/x.rs", Some(7))]
        );
    }

    fn cells(t: &[Candidate]) -> Vec<(i32, Range<u16>)> {
        t[0].spans.iter().map(|s| (s.row, s.cols.clone())).collect()
    }

    #[test]
    fn a_wrapped_link_covers_all_its_rows() {
        let t = term(6, 10, "\u{4f60} src/orders.rs:42:5 x");
        for at in [Point { row: 0, col: 3 }, Point { row: 1, col: 5 }] {
            let found = candidates(&t, at);
            assert_eq!(found[0].text, "src/orders.rs:42:5");
            assert_eq!(cells(&found), [(0, 3..10), (1, 0..10), (2, 0..1)]);
        }
        assert!(
            candidates(&t, Point { row: 0, col: 2 }).is_empty(),
            "the blank"
        );
        assert!(
            candidates(&t, Point { row: 4, col: 0 }).is_empty(),
            "an empty row"
        );
        assert!(
            candidates(&t, Point { row: 9, col: 0 }).is_empty(),
            "no row"
        );
    }

    #[test]
    fn a_marked_link_is_its_target_over_all_its_rows() {
        let link = |uri: &str| format!("a \x1b]8;id=1;{uri}\x1b\\b.rs\r\nmore\x1b]8;;\x1b\\ z");
        let t = term(4, 20, &link("https://x.dev/1"));
        let found = candidates(&t, Point { row: 1, col: 1 });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].names, Named::Web("https://x.dev/1".into()));
        assert_eq!(cells(&found), [(0, 2..6), (1, 0..4)]);
        // A refused target is not read as text either.
        let t = term(4, 20, &link("ftp://x.dev"));
        assert!(candidates(&t, Point { row: 0, col: 2 }).is_empty());
    }

    /// A folder with `work/src/a.rs`, `work/b/c.rs`, `work/Makefile`,
    /// `work/test/`, `home/h.txt` and `out/o.txt`.
    struct Disk {
        dir: tempfile::TempDir,
    }

    impl Disk {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            for file in [
                "work/src/a.rs",
                "work/b/c.rs",
                "work/Makefile",
                "work/test/t.rs",
                "home/h.txt",
                "out/o.txt",
                "out/sub/x.txt",
            ] {
                let path = dir.path().join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "").unwrap();
            }
            Self { dir }
        }

        fn at(&self, path: &str) -> PathBuf {
            self.dir.path().join(path)
        }

        fn places(&self, now: &str) -> Places {
            Places {
                now: Some(self.at(now)),
                start: Some(self.at("out")),
                folders: vec![self.at("work")],
                home: Some(self.at("home")),
            }
        }

        fn open(&self, text: &str, needle: &str, now: &str) -> Option<LinkTarget> {
            let found: Vec<Candidate> = at(text, needle)
                .into_iter()
                .map(|(range, names)| Candidate {
                    spans: Vec::new(),
                    text: text[range].to_owned(),
                    names,
                })
                .collect();
            resolve(&found, &self.places(now)).map(|l| l.target)
        }

        fn file(&self, path: &str, line: Option<u32>) -> Option<LinkTarget> {
            Some(LinkTarget::File {
                path: self.at(path),
                line,
                column: None,
            })
        }
    }

    #[test]
    fn a_relative_path_is_looked_for_in_order() {
        let d = Disk::new();
        std::fs::write(d.at("out/Makefile"), "").unwrap();
        assert_eq!(
            d.open("a.rs:3", "a", "work/src"),
            d.file("work/src/a.rs", Some(3))
        );
        assert_eq!(
            d.open("Makefile", "M", "work"),
            d.file("work/Makefile", None)
        );
        assert_eq!(
            d.open("Makefile", "M", "home"),
            d.file("out/Makefile", None),
            "the start"
        );
        assert_eq!(
            d.open("src/a.rs", "a", "home"),
            d.file("work/src/a.rs", None),
            "a folder"
        );
        assert_eq!(d.open("~/h.txt", "h", "work"), d.file("home/h.txt", None));
        assert_eq!(
            d.open("../b/c.rs", "c", "work/src"),
            d.file("work/b/c.rs", None)
        );
        assert_eq!(
            d.open("./src//a.rs", "a", "work"),
            d.file("work/src/a.rs", None)
        );
        assert_eq!(d.open("nothing.rs:3", "n", "work"), None);
        let full = format!("{}:7", d.at("out/o.txt").display());
        assert_eq!(d.open(&full, "o.txt", "work"), d.file("out/o.txt", Some(7)));
    }

    #[test]
    fn the_sides_of_a_diff_are_dropped_last() {
        let d = Disk::new();
        assert_eq!(
            d.open("+++ b/src/a.rs", "src", "work"),
            d.file("work/src/a.rs", None)
        );
        assert_eq!(
            d.open("--- a/src/a.rs", "src", "work"),
            d.file("work/src/a.rs", None)
        );
        // `b/c.rs` is a file here.
        std::fs::write(d.at("work/c.rs"), "").unwrap();
        assert_eq!(
            d.open("+++ b/c.rs", "c.rs", "work"),
            d.file("work/b/c.rs", None)
        );
        assert_eq!(d.open("--- /dev/null", "null", "work"), None, "a device");
    }

    #[test]
    fn folders_open_in_the_workspace_only_and_not_for_a_word() {
        let d = Disk::new();
        let folder = |p: &str| Some(LinkTarget::Folder(d.at(p)));
        assert_eq!(d.open("test/", "t", "work"), folder("work/test"));
        assert_eq!(d.open("./test", "t", "work"), folder("work/test"));
        assert_eq!(d.open("test result: ok", "t", "work"), None);
        assert_eq!(d.open("sub/", "s", "out"), None);
    }

    #[cfg(unix)]
    #[test]
    fn pipes_are_refused_and_symbolic_links_lead_to_one_path() {
        let d = Disk::new();
        let made = std::process::Command::new("mkfifo")
            .arg(d.at("work/pipe.txt"))
            .status();
        assert!(made.unwrap().success());
        assert_eq!(d.open("pipe.txt", "p", "work"), None);
        // The system reports the shell in the real folder.
        std::os::unix::fs::symlink(d.at("work"), d.at("link")).unwrap();
        let mut places = d.places("work");
        places.folders = vec![d.at("link")];
        places.now = Some(d.at("work").canonicalize().unwrap());
        let names = Named::Path {
            path: "src/a.rs".into(),
            line: None,
            column: None,
        };
        let candidate = Candidate {
            spans: Vec::new(),
            text: String::new(),
            names,
        };
        let found = resolve(&[candidate], &places).unwrap();
        assert_eq!(Some(found.target), d.file("link/src/a.rs", None));
    }

    #[test]
    fn a_label_has_the_position() {
        let d = Disk::new();
        let target = LinkTarget::File {
            path: "/x/a.rs".into(),
            line: Some(4),
            column: Some(2),
        };
        assert_eq!(target.label(), "/x/a.rs:4:2");
        assert!(!target.still_there());
        assert!(d.open("Makefile", "M", "work").unwrap().still_there());
    }
}
