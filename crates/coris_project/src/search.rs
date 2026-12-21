//! Searching the files of a folder for a query (`specs/010-search`).
//!
//! A [`Query`] compiles to a [`Matcher`]; [`search_folder`] walks one folder
//! in parallel and reports one [`FileResult`] per file with matches. The walk
//! reads files and nothing else: it runs no program, writes nothing and never
//! enters `.git`.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ignore::{WalkBuilder, WalkState};
use regex::{Regex, RegexBuilder};

use crate::doc::MAX_FILE_BYTES;

/// At most this many matches are listed for one search.
pub const LIMIT: usize = 10_000;
/// A NUL byte in this many leading bytes marks a binary file.
const BINARY_PROBE: usize = 8 * 1024;
/// Longer lines are cut to a window around their first match.
const MAX_LINE: usize = 240;
/// Bytes kept before the first match in a cut line.
const BEFORE: usize = 40;
const ELLIPSIS: &str = "\u{2026}";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Query {
    /// The compiled query, or the reason the expression is not valid.
    pub fn matcher(&self) -> Result<Matcher, String> {
        let pattern = if self.regex {
            self.text.clone()
        } else {
            regex::escape(&self.text)
        };
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.match_case)
            .size_limit(1 << 22)
            .build()
            .map(|re| Matcher {
                re,
                whole_word: self.whole_word,
            })
            .map_err(|e| match e {
                regex::Error::Syntax(text) => text
                    .lines()
                    .rev()
                    .find(|l| l.starts_with("error:"))
                    .unwrap_or("not a valid expression")
                    .trim_start_matches("error: ")
                    .to_string(),
                regex::Error::CompiledTooBig(_) => "the expression is too large".into(),
                _ => "not a valid expression".into(),
            })
    }
}

/// A compiled query.
#[derive(Debug, Clone)]
pub struct Matcher {
    re: Regex,
    /// Matches must stand as whole words (`is_whole_word`).
    whole_word: bool,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// VS Code's whole word: a side of the match is a word boundary unless the
/// character outside it and the one inside it are both word characters, so
/// a query that starts or ends with punctuation (`Code"`) still matches.
fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let joined = |outside: Option<char>, inside: Option<char>| {
        outside.is_some_and(is_word_char) && inside.is_some_and(is_word_char)
    };
    let hit = &text[range.clone()];
    !joined(text[..range.start].chars().next_back(), hit.chars().next())
        && !joined(text[range.end..].chars().next(), hit.chars().next_back())
}

/// One line with matches, as the result list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMatch {
    /// Zero-based line number.
    pub line: u32,
    /// Zero-based character column of the first match in the whole line.
    pub column: u32,
    /// The line, cut around its first match when long.
    pub text: String,
    /// Byte ranges of the matches inside `text`.
    pub ranges: Vec<Range<usize>>,
}

/// The matches of one file, `path` relative to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileResult {
    pub path: PathBuf,
    pub matches: Vec<LineMatch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    pub hide_ignored: bool,
    pub limit: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            hide_ignored: true,
            limit: LIMIT,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Outcome {
    pub truncated: bool,
    pub cancelled: bool,
}

impl Matcher {
    pub fn is_match(&self, text: &str) -> bool {
        self.hits(text).next().is_some()
    }

    /// Byte ranges of every non-empty match in `text`.
    pub fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        self.hits(text).collect()
    }

    fn hits<'a>(&'a self, text: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        let whole_word = self.whole_word;
        self.re
            .find_iter(text)
            .map(|m| m.range())
            .filter(move |r| !r.is_empty() && (!whole_word || is_whole_word(text, r)))
    }

    /// The matching lines of `text`.
    pub fn lines(&self, text: &str) -> Vec<LineMatch> {
        let mut out = Vec::new();
        for (number, line) in text.split('\n').enumerate() {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let ranges = self.ranges(line);
            if let Some(first) = ranges.first() {
                let column = line[..first.start].chars().count() as u32;
                let (text, ranges) = cut(line, &ranges);
                out.push(LineMatch {
                    line: number as u32,
                    column,
                    text,
                    ranges,
                });
            }
        }
        out
    }
}

fn floor_boundary(s: &str, mut at: usize) -> usize {
    while at > 0 && !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Cuts a long line to a window that shows its first match.
fn cut(line: &str, ranges: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    if line.len() <= MAX_LINE {
        return (line.to_string(), ranges.to_vec());
    }
    let start = floor_boundary(line, ranges[0].start.saturating_sub(BEFORE));
    let end = floor_boundary(line, (start + MAX_LINE).min(line.len()));
    let mut text = String::new();
    let shift = if start > 0 {
        text.push_str(ELLIPSIS);
        ELLIPSIS.len()
    } else {
        0
    };
    text.push_str(&line[start..end]);
    if end < line.len() {
        text.push_str(ELLIPSIS);
    }
    let ranges = ranges
        .iter()
        .filter(|r| r.start < end)
        .map(|r| (r.start - start + shift)..(r.end.min(end) - start + shift))
        .collect();
    (text, ranges)
}

/// Searches one file for the matcher; `None` when the file is
/// skipped (too large, binary, unreadable) or has no match.
fn search_file(path: &Path, matcher: &Matcher) -> Option<Vec<LineMatch>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.iter().take(BINARY_PROBE).any(|b| *b == 0) {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    if !matcher.is_match(&text) {
        return None;
    }
    let lines = matcher.lines(&text);
    (!lines.is_empty()).then_some(lines)
}

/// Walks `root` and calls `found` for each file with matches, in no
/// particular order. `count` is shared by every folder of one search so the
/// limit applies to the whole search.
pub fn search_folder(
    root: &Path,
    matcher: &Matcher,
    options: &SearchOptions,
    cancel: &AtomicBool,
    count: &AtomicUsize,
    found: &(dyn Fn(FileResult) + Sync),
) -> Outcome {
    let truncated = AtomicBool::new(false);
    let hide = options.hide_ignored;
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .ignore(false)
        .git_ignore(hide)
        .git_exclude(hide)
        .git_global(hide)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git")
        .build_parallel();
    walker.run(|| {
        Box::new(|entry| {
            if cancel.load(Ordering::Relaxed) || truncated.load(Ordering::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                return WalkState::Continue;
            }
            let Some(mut matches) = search_file(entry.path(), matcher) else {
                return WalkState::Continue;
            };
            let n: usize = matches.iter().map(|m| m.ranges.len()).sum();
            let before = count.fetch_add(n, Ordering::SeqCst);
            if before >= options.limit {
                truncated.store(true, Ordering::Relaxed);
                return WalkState::Quit;
            }
            if before + n > options.limit {
                // Keep matches up to the limit, then stop.
                let mut room = options.limit - before;
                matches.retain_mut(|m| {
                    if room == 0 {
                        return false;
                    }
                    m.ranges.truncate(room);
                    room -= m.ranges.len();
                    true
                });
                truncated.store(true, Ordering::Relaxed);
            }
            let path = entry
                .path()
                .strip_prefix(root)
                .unwrap_or(entry.path())
                .to_path_buf();
            found(FileResult { path, matches });
            if truncated.load(Ordering::Relaxed) {
                WalkState::Quit
            } else {
                WalkState::Continue
            }
        })
    });
    Outcome {
        truncated: truncated.load(Ordering::Relaxed),
        cancelled: cancel.load(Ordering::Relaxed),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Mutex;

    use tempfile::tempdir;

    use super::*;

    fn q(text: &str) -> Query {
        Query {
            text: text.into(),
            ..Query::default()
        }
    }

    fn put(root: &Path, rel: &str, text: &[u8]) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn run(root: &Path, query: &Query, options: SearchOptions) -> (Vec<FileResult>, Outcome) {
        let matcher = query.matcher().unwrap();
        let out = Mutex::new(Vec::new());
        let outcome = search_folder(
            root,
            &matcher,
            &options,
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
            &|r| out.lock().unwrap().push(r),
        );
        let mut files = out.into_inner().unwrap();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        (files, outcome)
    }

    fn paths(files: &[FileResult]) -> Vec<String> {
        files
            .iter()
            .map(|f| f.path.to_string_lossy().replace('\\', "/"))
            .collect()
    }

    #[test]
    fn literal_text_escapes_regex_characters() {
        let m = q("a.b(").matcher().unwrap();
        assert!(m.is_match("x a.b( y"));
        assert!(!m.is_match("axb("));
    }

    #[test]
    fn case_whole_word_and_regex() {
        let text = "Refund refund refunded";
        assert_eq!(q("refund").matcher().unwrap().ranges(text).len(), 3);
        let case = Query {
            match_case: true,
            ..q("refund")
        };
        assert_eq!(case.matcher().unwrap().ranges(text), vec![7..13, 14..20]);
        let word = Query {
            whole_word: true,
            ..q("refund")
        };
        assert_eq!(word.matcher().unwrap().ranges(text), vec![0..6, 7..13]);
        let re = Query {
            regex: true,
            ..q(r"refund\w+")
        };
        assert_eq!(re.matcher().unwrap().ranges(text), vec![14..22]);
    }

    #[test]
    fn whole_word_allows_a_query_that_starts_or_ends_with_punctuation() {
        let word = |text: &str| {
            Query {
                whole_word: true,
                ..q(text)
            }
            .matcher()
            .unwrap()
        };
        // VS Code: a side is a word boundary unless both the character
        // outside the match and the one inside it are word characters.
        assert_eq!(word("Code\"").ranges(r#""Claude Code", x"#), vec![8..13]);
        assert_eq!(word("Code\"").ranges("Code\""), vec![0..5]);
        assert_eq!(word("Code\"").ranges("XCode\""), Vec::<Range<usize>>::new());
        assert_eq!(word("\"Code").ranges("(\"Code)"), vec![1..6]);
        assert_eq!(word("\"Code").ranges("\"Coder"), Vec::<Range<usize>>::new());
        assert_eq!(word(".rs").ranges("main.rs"), vec![4..7]);
        assert!(word("Code\"").is_match("say Code\" now"));
        assert!(!word("Code\"").is_match("XCode\""));
    }

    #[test]
    fn an_invalid_expression_says_why() {
        let bad = Query {
            regex: true,
            ..q("ref(")
        };
        let e = bad.matcher().unwrap_err();
        assert!(!e.is_empty());
        assert!(!e.contains('\n'));
    }

    #[test]
    fn lines_are_numbered_and_lose_their_carriage_return() {
        let m = q("x").matcher().unwrap();
        let lines = m.lines("a\r\nbx\r\nc x x\n");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].line, 1);
        assert_eq!(lines[0].text, "bx");
        assert_eq!(lines[0].column, 1);
        assert_eq!(lines[1].ranges, vec![2..3, 4..5]);
    }

    #[test]
    fn the_column_counts_characters() {
        let m = q("x").matcher().unwrap();
        assert_eq!(m.lines("ééx")[0].column, 2);
    }

    #[test]
    fn a_long_line_is_cut_around_its_first_match() {
        let line = format!("{}needle{}", "a".repeat(500), "b".repeat(500));
        let m = q("needle").matcher().unwrap();
        let l = &m.lines(&line)[0];
        assert!(l.text.starts_with(ELLIPSIS) && l.text.ends_with(ELLIPSIS));
        assert!(l.text.len() <= MAX_LINE + 2 * ELLIPSIS.len());
        assert_eq!(&l.text[l.ranges[0].clone()], "needle");
        assert_eq!(l.column, 500);
    }

    #[test]
    fn ignored_files_are_skipped_only_when_asked() {
        let d = tempdir().unwrap();
        put(d.path(), ".gitignore", b"target/\n*.log\n!keep.log\n");
        put(d.path(), "src/a.rs", b"refund\n");
        put(d.path(), "target/b.rs", b"refund\n");
        put(d.path(), "x.log", b"refund\n");
        put(d.path(), "keep.log", b"refund\n");
        put(d.path(), "sub/.gitignore", b"gen.rs\n");
        put(d.path(), "sub/gen.rs", b"refund\n");
        let (files, _) = run(d.path(), &q("refund"), SearchOptions::default());
        assert_eq!(paths(&files), vec!["keep.log", "src/a.rs"]);
        let all = SearchOptions {
            hide_ignored: false,
            ..SearchOptions::default()
        };
        let (files, _) = run(d.path(), &q("refund"), all);
        assert_eq!(
            paths(&files),
            vec!["keep.log", "src/a.rs", "sub/gen.rs", "target/b.rs", "x.log"]
        );
    }

    #[test]
    fn git_binary_and_large_files_are_never_searched() {
        let d = tempdir().unwrap();
        put(d.path(), ".git/config", b"refund\n");
        put(d.path(), "bin.dat", b"refund\0\n");
        put(d.path(), ".hidden.rs", b"refund\n");
        let mut big = vec![b'a'; MAX_FILE_BYTES as usize];
        big.extend_from_slice(b"refund");
        put(d.path(), "big.txt", &big);
        let all = SearchOptions {
            hide_ignored: false,
            ..SearchOptions::default()
        };
        let (files, _) = run(d.path(), &q("refund"), all);
        assert_eq!(paths(&files), vec![".hidden.rs"]);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let outside = tempdir().unwrap();
        put(outside.path(), "secret.rs", b"refund\n");
        let d = tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), d.path().join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.rs"), d.path().join("f.rs"))
            .unwrap();
        let (files, _) = run(d.path(), &q("refund"), SearchOptions::default());
        assert!(files.is_empty());
    }

    #[test]
    fn the_limit_is_shared_and_cuts_the_search() {
        let a = tempdir().unwrap();
        let b = tempdir().unwrap();
        put(a.path(), "a.txt", "x\n".repeat(6).as_bytes());
        put(b.path(), "b.txt", "x\n".repeat(6).as_bytes());
        let m = q("x").matcher().unwrap();
        let options = SearchOptions {
            hide_ignored: true,
            limit: 8,
        };
        let count = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let listed = AtomicUsize::new(0);
        let found = |r: FileResult| {
            listed.fetch_add(
                r.matches.iter().map(|m| m.ranges.len()).sum(),
                Ordering::SeqCst,
            );
        };
        let first = search_folder(a.path(), &m, &options, &cancel, &count, &found);
        assert!(!first.truncated);
        let second = search_folder(b.path(), &m, &options, &cancel, &count, &found);
        assert!(second.truncated);
        assert_eq!(listed.load(Ordering::SeqCst), 8);
    }

    #[test]
    fn a_cancelled_search_reports_nothing() {
        let d = tempdir().unwrap();
        put(d.path(), "a.txt", b"x\n");
        let m = q("x").matcher().unwrap();
        let cancel = AtomicBool::new(true);
        let hits = AtomicUsize::new(0);
        let outcome = search_folder(
            d.path(),
            &m,
            &SearchOptions::default(),
            &cancel,
            &AtomicUsize::new(0),
            &|_| {
                hits.fetch_add(1, Ordering::SeqCst);
            },
        );
        assert!(outcome.cancelled);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn first_results_within_a_second_on_100_000_files() {
        let d = tempdir().unwrap();
        for i in 0..100_000 {
            let dir = d.path().join(format!("d{}", i / 1000));
            if i % 1000 == 0 {
                fs::create_dir_all(&dir).unwrap();
            }
            let body = if i % 997 == 0 {
                "fn refund() {}\n"
            } else {
                "fn other() {}\n"
            };
            fs::write(dir.join(format!("f{i}.rs")), body).unwrap();
        }
        let m = q("refund").matcher().unwrap();
        let first = Mutex::new(None);
        let start = std::time::Instant::now();
        let outcome = search_folder(
            d.path(),
            &m,
            &SearchOptions::default(),
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
            &|_| {
                first.lock().unwrap().get_or_insert_with(|| start.elapsed());
            },
        );
        let first = first.into_inner().unwrap().expect("found something");
        eprintln!("first {first:?}, all {:?}", start.elapsed());
        assert!(!outcome.truncated);
        assert!(first.as_millis() < 1000, "first result after {first:?}");
    }
}
