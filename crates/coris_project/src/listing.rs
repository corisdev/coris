//! A copy of a list of results (`specs/080-search-results-out`): what was
//! asked, and the files with their lines. It makes the text for an agent's
//! message box or the clipboard, and the rows of a results tab with the lines
//! around each match. It knows nothing of the screen, writes nothing and logs
//! nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::search::{FileResult, LineMatch, Request, searched_text, shorten, split};

/// Bytes of a message to an agent, at most.
pub const MESSAGE_BYTES: usize = 16 * 1024;
/// Room for "… and 10,000 more in 10,000 files".
const LEFT_OUT_BYTES: usize = 80;
/// Lines shown on each side of a match.
const CONTEXT: u32 = 2;

/// What gave the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Search(Request),
    /// "References to", then the symbol.
    Symbol {
        heading: &'static str,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub subject: Subject,
    /// Name and root.
    pub folders: Vec<(String, PathBuf)>,
    /// Each with the index of its folder, in the order shown; none without
    /// lines.
    pub files: Vec<(usize, FileResult)>,
    /// The list stopped at its limit.
    pub first: bool,
}

/// Whose message box gets a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reader {
    /// Paths under one of these are relative to it, others in full.
    pub folders: Vec<PathBuf>,
    /// For a session in its own worktree, the folders the lines come from,
    /// each with its branch.
    pub elsewhere: Vec<(String, Option<String>)>,
}

/// A line near a match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Around {
    /// Zero-based.
    pub line: u32,
    pub text: String,
}

/// A row of a results tab, by index in the listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetRow {
    File(usize),
    Match(usize, usize),
    /// Into the lines around the matches of the file.
    Around(usize, usize),
    /// Lines of the file that are left out.
    Gap,
    /// Between two files.
    Space,
}

/// The quoted part of a text.
struct Block {
    text: String,
    /// Matches in it.
    sent: usize,
    /// Files with a match that is not in it.
    files_left: usize,
}

/// 10000 → "10,000".
pub fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `/` on every platform.
fn slashes(path: &Path) -> String {
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

/// The longest run of backticks in `text`.
fn backticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// `text` as a code span that nothing in it ends.
pub fn quoted(text: &str) -> String {
    let fence = "`".repeat(backticks(text) + 1);
    // A backtick at an end would join the fence.
    let gap = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{fence}{gap}{text}{gap}{fence}")
}

impl Listing {
    /// An empty list over these folders: name and root.
    pub fn new(subject: Subject, folders: Vec<(String, PathBuf)>) -> Self {
        Self {
            subject,
            folders,
            files: Vec::new(),
            first: false,
        }
    }

    /// Takes in found files of a search that began with an empty listing;
    /// they are kept in the order of folder and path.
    pub fn add(&mut self, found: Vec<(usize, FileResult)>) {
        self.files.extend(found);
        self.files
            .sort_by(|(a, x), (b, y)| (a, &x.path).cmp(&(b, &y.path)));
    }

    /// The matches in the list.
    pub fn count(&self) -> usize {
        let lines = self.files.iter().flat_map(|(_, f)| &f.matches);
        lines.map(|m| m.count).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The path of a file of the list.
    pub fn path(&self, file: usize) -> PathBuf {
        let (folder, result) = &self.files[file];
        self.folders[*folder].1.join(&result.path)
    }

    /// Whether the files are of more than one folder.
    pub fn has_many_folders(&self) -> bool {
        self.files.windows(2).any(|two| two[0].0 != two[1].0)
    }

    /// What was searched, apart from patterns: "in api, open editors only".
    pub fn scope(&self) -> Option<String> {
        let Subject::Search(asked) = &self.subject else {
            return None;
        };
        let mut words = self.whole_folders(asked);
        words.extend(toggles(asked));
        (!words.is_empty()).then(|| words.join(", "))
    }

    fn whole_folders(&self, asked: &Request) -> Vec<String> {
        let names: Vec<&str> = self.folders.iter().map(|(n, _)| n.as_str()).collect();
        let (whole, _) = asked.included(&names);
        match whole.is_empty() {
            true => Vec::new(),
            false => vec![format!("in {}", shorten(&whole.join(", ")))],
        }
    }

    /// "Results for “refund” (match case): 11 in 4 files".
    pub fn heading(&self) -> String {
        let what = match &self.subject {
            Subject::Symbol { heading, name } => format!("{heading} {}", shorten(name)),
            Subject::Search(asked) => {
                let mut words: Vec<String> = [
                    (asked.query.match_case, "match case"),
                    (asked.query.whole_word, "whole word"),
                    (asked.query.regex, "regular expression"),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, word)| word.to_owned())
                .collect();
                words.extend(self.whole_folders(asked));
                let names: Vec<&str> = self.folders.iter().map(|(n, _)| n.as_str()).collect();
                let (_, include) = asked.included(&names);
                for (word, patterns) in [("files", include), ("not", split(&asked.exclude))] {
                    if !patterns.is_empty() {
                        words.push(format!("{word} {}", shorten(&patterns.join(", "))));
                    }
                }
                words.extend(toggles(asked));
                let words = match words.is_empty() {
                    true => String::new(),
                    false => format!(" ({})", words.join(", ")),
                };
                let query = shorten(&asked.query.text);
                format!("Results for \u{201c}{query}\u{201d}{words}")
            }
        };
        let count = group(self.count());
        if self.first {
            return format!("{what}: the first {count}");
        }
        let files = self.files.len();
        let word = if files == 1 { "file" } else { "files" };
        format!("{what}: {count} in {} {word}", group(files))
    }

    /// The text for a message box, at most [`MESSAGE_BYTES`]: the heading,
    /// then the lines as quoted text. It ends with a line break, so that
    /// what is typed after it does not land on the closing fence.
    pub fn message(&self, to: &Reader) -> String {
        let mut head = self.heading();
        if !to.elsewhere.is_empty() {
            let from = to.elsewhere.iter().map(|(folder, branch)| match branch {
                Some(branch) => format!("{folder} on {branch}"),
                None => folder.clone(),
            });
            let from = shorten(&from.collect::<Vec<_>>().join(" and "));
            head.push_str(&format!(
                "\nFrom {from}, not from this worktree; lines may differ"
            ));
        }
        let path = |file: usize| {
            let path = self.path(file);
            let folders = to.folders.iter();
            let inside = folders.filter_map(|f| path.strip_prefix(f).ok()).next();
            slashes(inside.unwrap_or(&path))
        };
        self.with_lines(head, MESSAGE_BYTES, path)
    }

    /// The whole list as text for the clipboard. With files of several
    /// folders each path starts with its folder's name.
    pub fn text(&self) -> String {
        let many = self.has_many_folders();
        self.with_lines(self.heading(), usize::MAX, |file| {
            self.shown_path(file, many)
        })
    }

    /// The path of a file in its folder; after the folder's name when `many`.
    fn shown_path(&self, file: usize, many: bool) -> String {
        let (folder, result) = &self.files[file];
        let path = slashes(&result.path);
        match many {
            true => format!("{}/{path}", self.folders[*folder].0),
            false => path,
        }
    }

    /// The first line of the list with its place, for the clipboard:
    /// "src/main.rs:12: fn main() {".
    pub fn first_line(&self) -> Option<String> {
        let line = self.files.first()?.1.matches.first()?;
        let path = self.shown_path(0, false);
        Some(format!("{path}:{}: {}", line.line + 1, line.text.trim()))
    }

    fn with_lines(&self, head: String, limit: usize, path: impl Fn(usize) -> String) -> String {
        // An empty line after the head, line breaks after both fences.
        let room = limit.saturating_sub(head.len() + 4);
        let count = self.count();
        let mut block = self.block(room, &path);
        if block.sent < count {
            block = self.block(room.saturating_sub(LEFT_OUT_BYTES), &path);
        }
        let fence = "`".repeat(fence_len(backticks(&block.text)));
        let mut out = format!("{head}\n\n{fence}\n{}{fence}\n", block.text);
        if block.sent < count {
            let files = block.files_left;
            out.push_str(&format!(
                "\u{2026} and {} more in {} {}\n",
                group(count - block.sent),
                group(files),
                if files == 1 { "file" } else { "files" }
            ));
        }
        out
    }

    /// As many lines as fit in `room` with both fences.
    fn block(&self, room: usize, path: &impl Fn(usize) -> String) -> Block {
        let mut block = Block {
            text: String::new(),
            sent: 0,
            files_left: 0,
        };
        let mut longest = 0;
        for (at, (_, file)) in self.files.iter().enumerate() {
            for (n, line) in file.matches.iter().enumerate() {
                let mut piece = String::new();
                if n == 0 {
                    piece = format!("{}\n", path(at));
                }
                piece.push_str(&format!("{}: {}\n", line.line + 1, line.text.trim()));
                let run = longest.max(backticks(&piece));
                if block.text.len() + piece.len() + 2 * fence_len(run) > room {
                    block.files_left = self.files.len() - at;
                    return block;
                }
                longest = run;
                block.text.push_str(&piece);
                block.sent += line.count;
            }
        }
        block
    }

    /// The rows of a results tab. `context`: for each file the lines around
    /// its matches; `None` while they do not show.
    pub fn rows(&self, context: Option<&[Vec<Around>]>) -> Vec<SheetRow> {
        let mut rows = Vec::new();
        for (f, (_, file)) in self.files.iter().enumerate() {
            if f > 0 {
                rows.push(SheetRow::Space);
            }
            rows.push(SheetRow::File(f));
            let matches = file.matches.iter().enumerate();
            let mut lines: Vec<(u32, SheetRow)> = matches
                .map(|(m, line)| (line.line, SheetRow::Match(f, m)))
                .collect();
            let around = context.and_then(|c| c.get(f)).into_iter().flatten();
            lines.extend(
                around
                    .enumerate()
                    .map(|(a, line)| (line.line, SheetRow::Around(f, a))),
            );
            lines.sort_by_key(|(line, _)| *line);
            let mut last = None;
            for (line, row) in lines {
                if context.is_some() && last.is_some_and(|last| line > last + 1) {
                    rows.push(SheetRow::Gap);
                }
                last = Some(line);
                rows.push(row);
            }
        }
        rows
    }
}

/// Backticks of a fence around text whose longest run is `run`.
fn fence_len(run: usize) -> usize {
    run.max(2) + 1
}

/// The toggles in use that are not of the query.
fn toggles(asked: &Request) -> impl Iterator<Item = String> {
    [
        (asked.open_only, "open editors only"),
        (!asked.use_ignore, "ignored files too"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, word)| word.to_owned())
}

/// The lines around `matches` of the file, in order: two on each side of a
/// match, none for a line that reads differently now, and none at all for a
/// file the search would skip. Reads the file.
pub fn around(path: &Path, matches: &[LineMatch]) -> Vec<Around> {
    let Some(text) = searched_text(path) else {
        return Vec::new();
    };
    let line = |line: &'_ str| line.strip_suffix('\r').unwrap_or(line).to_owned();
    let mut lines: Vec<String> = text.split('\n').map(line).collect();
    if lines.last().is_some_and(String::is_empty) {
        // What follows the last line break is no line.
        lines.pop();
    }
    let mut found = BTreeMap::new();
    for m in matches {
        let same = lines.get(m.line as usize);
        if same.is_none_or(|line| m.mark.is_modified(line)) {
            continue;
        }
        for n in m.line.saturating_sub(CONTEXT)..=m.line + CONTEXT {
            if let Some(line) = lines.get(n as usize) {
                found.entry(n).or_insert_with(|| shorten(line));
            }
        }
    }
    for m in matches {
        found.remove(&m.line);
    }
    let around = |(line, text)| Around { line, text };
    found.into_iter().map(around).collect()
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::search::Query;

    fn found(path: &str, text: &str) -> FileResult {
        let query = Query {
            text: "x".into(),
            ..Query::default()
        };
        FileResult {
            path: path.into(),
            matches: query.matcher().unwrap().lines(text),
        }
    }

    fn request(text: &str) -> Request {
        Request {
            query: Query {
                text: text.into(),
                ..Query::default()
            },
            ..Request::default()
        }
    }

    /// A search for `x` in the folder `api` with these files.
    fn listing(files: &[(&str, &str)]) -> Listing {
        let folders = vec![
            ("api".into(), "/w/api".into()),
            ("web".into(), "/w/web".into()),
        ];
        let mut listing = Listing::new(Subject::Search(request("x")), folders);
        listing.add(files.iter().map(|(p, t)| (0, found(p, t))).collect());
        listing
    }

    fn api() -> Reader {
        Reader {
            folders: vec!["/w/api".into()],
            elsewhere: Vec::new(),
        }
    }

    #[test]
    fn found_files_are_kept_in_order_and_counted() {
        let mut l = listing(&[("b", "x x\n\nx")]);
        l.add(vec![(1, found("a", "x")), (0, found("a", "x"))]);
        let files: Vec<_> = l
            .files
            .iter()
            .map(|(f, r)| (*f, r.path.to_str().unwrap()))
            .collect();
        assert_eq!(files, [(0, "a"), (0, "b"), (1, "a")]);
        assert_eq!(l.count(), 5);
        assert!(l.has_many_folders());
        assert_eq!(l.path(2), Path::new("/w/web/a"));
    }

    #[test]
    fn the_heading_names_what_is_in_use() {
        let mut l = listing(&[("a", "x x"), ("b", "x")]);
        assert_eq!(l.heading(), "Results for “x”: 3 in 2 files");
        assert_eq!(l.scope(), None);
        l.subject = Subject::Search(Request {
            query: Query {
                text: "refund".into(),
                match_case: true,
                whole_word: true,
                regex: true,
            },
            include: "./api, *.rs, ./other".into(),
            exclude: "target,*.lock".into(),
            open_only: true,
            use_ignore: false,
        });
        assert_eq!(
            l.heading(),
            "Results for “refund” (match case, whole word, regular expression, in api, \
             files *.rs, ./other, not target, *.lock, open editors only, \
             ignored files too): 3 in 2 files"
        );
        assert_eq!(
            l.scope().unwrap(),
            "in api, open editors only, ignored files too"
        );
        l.subject = Subject::Symbol {
            heading: "Callers of",
            name: "refund".into(),
        };
        assert_eq!(l.heading(), "Callers of refund: 3 in 2 files");
        l.files.pop();
        assert_eq!(l.heading(), "Callers of refund: 2 in 1 file");
        l.first = true;
        assert_eq!(l.heading(), "Callers of refund: the first 2");
    }

    #[test]
    fn a_message_quotes_the_lines_by_file() {
        let l = listing(&[("src/a.rs", "  let x = 1;\n\nx()\r\n"), ("b", "x")]);
        assert_eq!(
            l.message(&api()),
            "Results for “x”: 3 in 2 files\n\n```\nb\n1: x\nsrc/a.rs\n1: let x = 1;\n3: x()\n```\n"
        );
        assert_eq!(l.text(), l.message(&api()));
        assert_eq!(l.first_line().unwrap(), "b:1: x");
    }

    #[test]
    fn paths_are_those_the_reader_can_open() {
        let mut l = listing(&[("a", "x")]);
        l.add(vec![(1, found("src/b", "x"))]);
        let message = l.message(&api());
        assert!(
            message.contains("\na\n1: x\n/w/web/src/b\n1: x\n"),
            "{message}"
        );
        assert!(l.text().contains("\napi/a\n1: x\nweb/src/b\n1: x\n"));
        let nowhere = l.message(&Reader::default());
        assert!(nowhere.contains("\n/w/api/a\n"), "{nowhere}");
    }

    #[test]
    fn a_worktree_is_told_where_the_lines_come_from() {
        let l = listing(&[("a", "x")]);
        let second = |elsewhere: &[(&str, Option<&str>)]| {
            let elsewhere = elsewhere
                .iter()
                .map(|(f, b)| (f.to_string(), b.map(str::to_owned)))
                .collect();
            let message = l.message(&Reader { elsewhere, ..api() });
            message.lines().nth(1).unwrap().to_owned()
        };
        assert_eq!(
            second(&[("api", Some("main"))]),
            "From api on main, not from this worktree; lines may differ"
        );
        assert_eq!(
            second(&[("api", Some("main")), ("web", None)]),
            "From api on main and web, not from this worktree; lines may differ"
        );
        assert_eq!(second(&[]), "");
    }

    #[test]
    fn nothing_in_the_lines_ends_the_quote() {
        let l = listing(&[("a", "x ```\n```` x\n@name x\n/command x"), ("we`ird", "x")]);
        let message = l.message(&api());
        let fence = "`````";
        let (head, rest) = message.split_once(&format!("{fence}\n")).unwrap();
        assert_eq!(head, "Results for “x”: 5 in 2 files\n\n");
        let (block, after) = rest.split_once(&format!("{fence}\n")).unwrap();
        assert_eq!(after, "");
        assert!(
            block.contains("3: @name x\n4: /command x\nwe`ird\n"),
            "{block}"
        );

        assert_eq!(quoted("a"), "`a`");
        assert_eq!(quoted("a `b` c"), "``a `b` c``");
        assert_eq!(quoted("``"), "``` `` ```");
    }

    /// Matches in the lines of a message, and those it says are left out.
    fn sums(message: &str) -> (usize, usize) {
        let sent = message
            .lines()
            .filter(|l| {
                l.split_once(": ")
                    .is_some_and(|(n, _)| n.parse::<u32>().is_ok())
            })
            .map(|l| l.matches('x').count())
            .sum();
        let left = message.lines().last().unwrap();
        let left = left.strip_prefix("\u{2026} and ").map_or(0, |l| {
            let (n, _) = l.split_once(' ').unwrap();
            n.replace(',', "").parse().unwrap()
        });
        (sent, left)
    }

    #[test]
    fn a_message_stops_at_a_whole_line_under_its_limit() {
        // Around the size where the last line fits or does not.
        let mut cut = 0;
        for lines in 1_250..1_400 {
            let l = listing(&[("a", &"x é x\n".repeat(lines)), ("b", "x"), ("c", "x")]);
            let message = l.message(&api());
            assert!(message.len() <= MESSAGE_BYTES, "{}", message.len());
            let (sent, left) = sums(&message);
            assert_eq!(sent + left, l.count());
            if left > 0 {
                cut += 1;
                assert!(message.len() > MESSAGE_BYTES - 200, "{}", message.len());
            } else {
                assert_eq!(message, l.text());
            }
        }
        assert!((1..150).contains(&cut), "both cases came up: {cut}");

        // A file cut in the middle is one of those left out.
        let l = listing(&[("a", &"x\n".repeat(5_000)), ("b", "x")]);
        let message = l.message(&api());
        assert!(message.ends_with(" more in 2 files\n"));
        assert_eq!(sums(&l.text()), (5_001, 0));
    }

    #[test]
    fn a_long_query_leaves_room_for_lines() {
        let mut l = listing(&[("a", "x"), ("b", &("`".repeat(300) + "x")), ("c", "x\n")]);
        l.subject = Subject::Search(Request {
            include: "é".repeat(20_000),
            exclude: "é".repeat(20_000),
            ..request(&"é".repeat(20_000))
        });
        let message = l.message(&api());
        assert!(message.len() < 3_000);
        assert!(message.contains("\nc\n1: x\n"));
    }

    fn sheet(listing: &Listing, context: Option<&[Vec<Around>]>) -> Vec<String> {
        let show = |row: &SheetRow| match *row {
            SheetRow::File(f) => listing.files[f].1.path.display().to_string(),
            SheetRow::Match(f, m) => format!(">{}", listing.files[f].1.matches[m].line),
            SheetRow::Around(f, a) => format!(" {}", context.unwrap()[f][a].line),
            SheetRow::Gap => "...".into(),
            SheetRow::Space => String::new(),
        };
        listing.rows(context).iter().map(show).collect()
    }

    #[test]
    fn rows_join_the_lines_around_matches_where_they_meet() {
        let d = tempdir().unwrap();
        // Matches on lines 0, 4, 9 and 15 of 17.
        let mut lines = vec!["-"; 17];
        for n in [0, 4, 9, 15] {
            lines[n] = "x";
        }
        let text = lines.join("\r\n") + "\r\n";
        let path = d.path().join("a");
        std::fs::write(&path, &text).unwrap();
        let mut l = listing(&[("a", &text), ("b", "x")]);
        l.folders[0].1 = d.path().into();
        assert_eq!(
            sheet(&l, None),
            ["a", ">0", ">4", ">9", ">15", "", "b", ">0"]
        );
        let context: Vec<_> = (0..2)
            .map(|f| around(&l.path(f), &l.files[f].1.matches))
            .collect();
        assert_eq!(context[1], [], "the file is not there");
        assert_eq!(
            sheet(&l, Some(&context)),
            [
                "a", ">0", " 1", " 2", " 3", ">4", " 5", " 6", " 7", " 8", ">9", " 10", " 11",
                "...", " 13", " 14", ">15", " 16", "", "b", ">0"
            ]
        );
        assert_eq!(context[0][0].text, "-");
    }

    #[test]
    fn a_line_that_changed_has_no_lines_around_it() {
        let d = tempdir().unwrap();
        let path = d.path().join("a");
        let matches = found("a", "x\n-\n-\n-\n-\n-\nx").matches;
        std::fs::write(&path, "y\n-\n-\n-\n-\n-\nx").unwrap();
        let lines: Vec<u32> = around(&path, &matches).iter().map(|a| a.line).collect();
        assert_eq!(lines, [4, 5]);
        std::fs::write(&path, "x").unwrap();
        assert_eq!(around(&path, &matches), []);
        std::fs::write(&path, b"x\n\0").unwrap();
        assert_eq!(around(&path, &matches), []);
        let large = std::fs::File::create(&path).unwrap();
        large.set_len(crate::doc::MAX_FILE_BYTES + 1).unwrap();
        assert_eq!(around(&path, &matches), []);
    }
}
