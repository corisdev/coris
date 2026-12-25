//! Searching the files of a folder for a query (`specs/010-search`).
//!
//! A [`Query`] compiles to a [`Matcher`]; [`search_folder`] walks one folder
//! in parallel and reports one [`FileResult`] per file with matches. The walk
//! reads files and nothing else: it runs no program, writes nothing and never
//! enters `.git`. A [`PathFilter`] holds the "files to include" and "files to
//! exclude" fields (`specs/055-find-in-folder`).

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::{WalkBuilder, WalkState};
use regex::{Regex, RegexBuilder};

use crate::doc::{BOM, MAX_FILE_BYTES, SavedMark, is_binary};

/// At most this many matches are listed for one search.
pub const LIMIT: usize = 10_000;
/// Longer lines are cut to a window around their first match.
const MAX_LINE: usize = 240;
/// A longer match of a cut line has no preview (`072` R7).
const MAX_PREVIEW: usize = 1024;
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
            .multi_line(true)
            .size_limit(1 << 22)
            .build()
            .map(|re| Matcher {
                re,
                whole_word: self.whole_word,
                regex: self.regex,
                // As VS Code: only an expression that names a line break
                // matches over several lines, so `\s+$` stays on its line.
                by_line: self.regex && !names_line_break(&self.text),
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

/// Whether an expression holds `\n`, `\r` or `\W`.
fn names_line_break(expression: &str) -> bool {
    let mut chars = expression.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.next(), Some('n' | 'r' | 'W')) {
            return true;
        }
    }
    false
}

/// A compiled query.
#[derive(Debug, Clone)]
pub struct Matcher {
    re: Regex,
    /// Matches must stand as whole words (`is_whole_word`).
    whole_word: bool,
    /// The query is an expression, so a replacement may name its groups.
    regex: bool,
    /// Each line is searched on its own.
    by_line: bool,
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
    /// The whole line, to tell later whether it changed.
    pub mark: SavedMark,
    /// The matches of the whole line; more than `ranges` when it is cut.
    pub count: usize,
    /// For a cut line, the groups of each match in `ranges`, the whole match
    /// first; `None` for a match too long to preview. Else empty.
    pub long: Vec<Option<Vec<Option<String>>>>,
}

/// The matches of one file, `path` relative to the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileResult {
    pub path: PathBuf,
    pub matches: Vec<LineMatch>,
}

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub hide_ignored: bool,
    pub limit: usize,
    /// Which paths of the folder are searched; everything by default.
    pub filter: FolderFilter,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            hide_ignored: true,
            limit: LIMIT,
            filter: FolderFilter::default(),
        }
    }
}

/// Characters a glob reads specially; "Find in Folder…" escapes them.
const GLOB_CHARS: &str = "*?[]{},\\";
/// A seed longer than this many characters is not used.
const MAX_SEED: usize = 1000;

/// One comma-separated item of "files to include" or "files to exclude".
#[derive(Debug, Clone)]
struct Pattern {
    /// Set for `./<FolderName>/…` in a workspace with more than one folder.
    folder: Option<String>,
    /// The gitignore line; empty for the whole folder.
    line: String,
    /// Came from `./`.
    anchored: bool,
    /// The literal segments before the first glob character (anchored only).
    prefix: PathBuf,
}

/// The include and exclude fields of the Search tab, parsed.
#[derive(Debug, Clone, Default)]
pub struct PathFilter {
    include: Vec<Pattern>,
    exclude: Vec<Pattern>,
}

/// Splits a field on commas outside `{…}`, keeping `\`-escaped characters.
pub(crate) fn split(field: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let (mut depth, mut start, mut escaped) = (0usize, 0, false);
    for (i, c) in field.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                items.push(&field[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&field[start..]);
    items
        .into_iter()
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect()
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        out.push(if c == '\\' {
            chars.next().unwrap_or(c)
        } else {
            c
        });
    }
    out
}

/// VS Code's meaning of one item, as a gitignore line (research R2).
fn pattern(item: &str, folders: &[&str]) -> Pattern {
    let item = item.strip_suffix('/').unwrap_or(item);
    let Some(rest) = item.strip_prefix("./") else {
        let line = if item.contains('/') && !item.starts_with("**/") && !item.starts_with('/') {
            format!("**/{item}")
        } else {
            item.to_owned()
        };
        return Pattern {
            folder: None,
            line,
            anchored: false,
            prefix: PathBuf::new(),
        };
    };
    let (first, tail) = rest.split_once('/').unwrap_or((rest, ""));
    let name = unescape(first);
    let (folder, rest) = if folders.contains(&name.as_str()) {
        (Some(name), tail)
    } else {
        (None, rest)
    };
    let prefix = rest
        .split('/')
        .take_while(|seg| !seg.is_empty() && !seg.contains(|c| GLOB_CHARS.contains(c)))
        .collect();
    Pattern {
        folder,
        line: if rest.is_empty() {
            String::new()
        } else {
            format!("/{rest}")
        },
        anchored: true,
        prefix,
    }
}

/// Paths are relative to the folder; an unclosed `[` is an error, unlike git.
fn builder() -> GitignoreBuilder {
    let mut builder = GitignoreBuilder::new("");
    builder.allow_unclosed_class(false);
    builder
}

/// A matcher for these lines, or None when there are none.
fn gitignore<'a>(lines: impl Iterator<Item = &'a str>) -> Option<Gitignore> {
    let mut builder = builder();
    let mut any = false;
    for line in lines {
        // Checked in `PathFilter::parse`.
        any |= builder.add_line(None, line).is_ok();
    }
    any.then(|| builder.build().ok()).flatten()
}

impl PathFilter {
    /// `folders`: the workspace's folder names when it has more than one,
    /// else empty. Err: a message for the summary line.
    pub fn parse(include: &str, exclude: &str, folders: &[&str]) -> Result<PathFilter, String> {
        let mut parsed = [Vec::new(), Vec::new()];
        for (out, (field, label)) in parsed
            .iter_mut()
            .zip([(include, "files to include"), (exclude, "files to exclude")])
        {
            for item in split(field) {
                let p = pattern(item, folders);
                if !p.line.is_empty()
                    && let Err(e) = builder().add_line(None, &p.line)
                {
                    let why = match e {
                        ignore::Error::Glob { err, .. } => err,
                        e => e.to_string(),
                    };
                    return Err(format!("{label}: `{item}`: {why}"));
                }
                out.push(p);
            }
        }
        let [include, exclude] = parsed;
        Ok(PathFilter { include, exclude })
    }

    /// The filter for one folder; None = this folder is not searched.
    pub fn folder(&self, name: &str) -> Option<FolderFilter> {
        let mine = |p: &&Pattern| p.folder.as_deref().is_none_or(|f| f == name);
        let include: Vec<&Pattern> = self.include.iter().filter(mine).collect();
        let exclude: Vec<&Pattern> = self.exclude.iter().filter(mine).collect();
        if (!self.include.is_empty() && include.is_empty())
            || exclude.iter().any(|p| p.line.is_empty())
        {
            return None;
        }
        let whole = include.iter().any(|p| p.line.is_empty());
        let (include, prefixes) = if whole || include.is_empty() {
            (None, None)
        } else {
            let prefixes = include
                .iter()
                .all(|p| p.anchored)
                .then(|| include.iter().map(|p| p.prefix.clone()).collect());
            (gitignore(include.iter().map(|p| p.line.as_str())), prefixes)
        };
        Some(FolderFilter {
            include,
            exclude: gitignore(exclude.iter().map(|p| p.line.as_str())),
            prefixes,
            only: None,
        })
    }
}

/// What one folder's walk searches.
#[derive(Debug, Clone, Default)]
pub struct FolderFilter {
    /// None = every file.
    include: Option<Gitignore>,
    exclude: Option<Gitignore>,
    /// Set when every include pattern is anchored: only these subtrees.
    prefixes: Option<Vec<PathBuf>>,
    /// The open files, relative to the folder.
    only: Option<HashSet<PathBuf>>,
}

impl FolderFilter {
    /// Limits the search to these files, relative to the folder.
    pub fn only(self, files: HashSet<PathBuf>) -> FolderFilter {
        FolderFilter {
            only: Some(files),
            ..self
        }
    }

    /// Whether the walk enters the directory `rel_dir`.
    pub fn walks(&self, rel_dir: &Path) -> bool {
        if self
            .exclude
            .as_ref()
            .is_some_and(|g| g.matched_path_or_any_parents(rel_dir, true).is_ignore())
        {
            return false;
        }
        if let Some(prefixes) = &self.prefixes
            && !prefixes
                .iter()
                .any(|p| p.starts_with(rel_dir) || rel_dir.starts_with(p))
        {
            return false;
        }
        self.only
            .as_ref()
            .is_none_or(|files| files.iter().any(|f| f.starts_with(rel_dir)))
    }

    /// Whether the file `rel_file` is searched.
    pub fn searches(&self, rel_file: &Path) -> bool {
        let hit = |g: &Gitignore| g.matched_path_or_any_parents(rel_file, false).is_ignore();
        !self.exclude.as_ref().is_some_and(hit)
            && self.include.as_ref().is_none_or(hit)
            && self.only.as_ref().is_none_or(|f| f.contains(rel_file))
    }
}

fn escape_glob(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if GLOB_CHARS.contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A row of the result tree (View as Tree, `010` US4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeNode {
    /// A directory: its path in the folder (the deepest of a compressed
    /// chain), the text shown (`a/b` for a chain) and its depth, 0 directly
    /// under the folder.
    Dir {
        rel: PathBuf,
        label: String,
        depth: usize,
    },
    /// A file: its index in the paths given, and its depth.
    File { index: usize, depth: usize },
}

#[derive(Default)]
struct DirNode {
    dirs: std::collections::BTreeMap<String, DirNode>,
    files: Vec<(String, usize)>,
}

/// The result files as a tree, in the order of its rows: each directory's
/// directories before its files, both by name; a directory holding only
/// one directory shares its row with it, as VS Code's compressed folders.
pub fn result_tree(paths: &[&Path]) -> Vec<TreeNode> {
    let mut root = DirNode::default();
    for (index, path) in paths.iter().enumerate() {
        let names: Vec<String> = path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let Some((file, dirs)) = names.split_last() else {
            continue;
        };
        let mut node = &mut root;
        for dir in dirs {
            node = node.dirs.entry(dir.clone()).or_default();
        }
        node.files.push((file.clone(), index));
    }
    let mut out = Vec::new();
    emit(&root, Path::new(""), 0, &mut out);
    out
}

fn emit(node: &DirNode, at: &Path, depth: usize, out: &mut Vec<TreeNode>) {
    for (name, child) in &node.dirs {
        let (mut label, mut rel, mut dir) = (name.clone(), at.join(name), child);
        while dir.files.is_empty()
            && dir.dirs.len() == 1
            && let Some((next, inner)) = dir.dirs.iter().next()
        {
            label = format!("{label}/{next}");
            rel.push(next);
            dir = inner;
        }
        out.push(TreeNode::Dir {
            rel: rel.clone(),
            label,
            depth,
        });
        emit(dir, &rel, depth + 1, out);
    }
    let mut files: Vec<&(String, usize)> = node.files.iter().collect();
    files.sort();
    for (_, index) in files {
        out.push(TreeNode::File {
            index: *index,
            depth,
        });
    }
}

/// "Find in Folder…": the "files to include" text for `rel` in a folder.
/// `folder` is Some(name) only in a workspace with more than one folder.
pub fn folder_include(folder: Option<&str>, rel: &Path) -> String {
    let parts: Vec<String> = folder
        .map(escape_glob)
        .into_iter()
        .chain(
            rel.components()
                .map(|c| escape_glob(&c.as_os_str().to_string_lossy())),
        )
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("./{}", parts.join("/"))
    }
}

/// The word around `offset`: letters, digits and `_`.
fn word_at(text: &str, offset: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let offset = offset.min(text.len());
    let start = text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(offset, |(i, _)| i);
    let end = text[offset..]
        .char_indices()
        .find(|(_, c)| !is_word(*c))
        .map_or(text.len(), |(i, _)| offset + i);
    start..end
}

/// The query Find in Workspace starts with, from an editor's text and
/// selection (byte range); None = keep the field as it is.
pub fn seed(text: &str, selection: Range<usize>, regex: bool) -> Option<String> {
    let range = if selection.is_empty() {
        if !text.is_char_boundary(selection.start.min(text.len())) {
            return None;
        }
        word_at(text, selection.start)
    } else {
        selection
    };
    let s = text.get(range)?;
    if s.is_empty() || s.contains('\n') || s.chars().count() > MAX_SEED {
        return None;
    }
    Some(if regex {
        regex::escape(s)
    } else {
        s.to_owned()
    })
}

/// The replacement `with`, its groups and escapes filled in.
fn expand(with: &str, groups: &[Option<&str>]) -> String {
    let group = |n: usize| groups.get(n).copied().flatten().unwrap_or("");
    let mut out = String::new();
    let mut rest = with;
    while let Some(at) = rest.find(['$', '\\']) {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // What this stands for, and the bytes it takes after `$` or `\`.
        let special = match (rest.as_bytes()[at], after.as_bytes().first()) {
            (b'\\', Some(b'n')) => Some(("\n", 1)),
            (b'\\', Some(b't')) => Some(("\t", 1)),
            (b'\\', Some(b'\\')) => Some(("\\", 1)),
            (b'$', Some(b'$')) => Some(("$", 1)),
            (b'$', Some(b'&')) => Some((group(0), 1)),
            // The longest number that names a group.
            (b'$', Some(b'0'..=b'9')) => [2, 1].into_iter().find_map(|len| {
                let n: usize = after.get(..len)?.parse().ok()?;
                (n < groups.len() && (len == 1 || n >= 10)).then(|| (group(n), len))
            }),
            _ => None,
        };
        let (text, taken) = special.unwrap_or((&rest[at..=at], 0));
        out.push_str(text);
        rest = &after[taken..];
    }
    out + rest
}

/// `new` in the case of `old`, as VS Code's Preserve Case: all capitals, all
/// lower case or a first letter; words joined by `-` or `_`, as many in
/// both, each follow their own.
fn keep_case(old: &str, new: &str) -> String {
    let joint = |c: char| {
        let parts = old.split(c).count();
        parts > 1 && parts == new.split(c).count()
    };
    let joint = match (joint('-'), joint('_')) {
        (true, false) => Some('-'),
        (false, true) => Some('_'),
        _ => None,
    };
    if let Some(c) = joint {
        let parts: Vec<String> = old
            .split(c)
            .zip(new.split(c))
            .map(|(old, new)| keep_case(old, new))
            .collect();
        return parts.join(&c.to_string());
    }
    let (upper, lower) = (old.to_uppercase(), old.to_lowercase());
    if upper == lower {
        // No letters to follow.
        return new.to_owned();
    }
    if old == upper {
        return new.to_uppercase();
    }
    if old == lower {
        return new.to_lowercase();
    }
    let mut rest = new.chars();
    match (old.chars().next(), rest.next()) {
        (Some(o), Some(n)) if o.is_uppercase() => n.to_uppercase().chain(rest).collect(),
        _ => new.to_owned(),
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
        if !self.by_line {
            return self.hits(text).collect();
        }
        let mut start = 0;
        let mut out = Vec::new();
        for line in text.split('\n') {
            out.extend(self.hits(line).map(|r| r.start + start..r.end + start));
            start += line.len() + 1;
        }
        out
    }

    /// What the match at `range` of `text` becomes (`072` US4). For an
    /// expression `with` may hold `$1` to `$99`, `$0`, `$&`, `$$`, `\n`,
    /// `\t` and `\\`; `preserve_case` then gives it the case of the match.
    pub fn replacement(
        &self,
        text: &str,
        range: &Range<usize>,
        with: &str,
        preserve_case: bool,
    ) -> String {
        self.expanded(&self.groups(text, range), with, preserve_case)
    }

    /// The match at `range` of `text`, then its groups.
    fn groups<'a>(&self, text: &'a str, range: &Range<usize>) -> Vec<Option<&'a str>> {
        if self.regex {
            let line = if self.by_line {
                text[..range.start].rfind('\n').map_or(0, |at| at + 1)
                    ..text[range.end..]
                        .find('\n')
                        .map_or(text.len(), |at| range.end + at)
            } else {
                0..text.len()
            };
            let found = self
                .re
                .captures_at(&text[line.clone()], range.start - line.start);
            if let Some(found) = found {
                return found.iter().map(|g| g.map(|g| g.as_str())).collect();
            }
        }
        vec![Some(&text[range.clone()])]
    }

    fn expanded(&self, groups: &[Option<&str>], with: &str, preserve_case: bool) -> String {
        let new = if self.regex {
            expand(with, groups)
        } else {
            with.to_owned()
        };
        match groups.first() {
            Some(Some(old)) if preserve_case => keep_case(old, &new),
            _ => new,
        }
    }

    /// What the `i`th match shown of a found line becomes, as
    /// [`Matcher::replacement`]; `None` when it is too long to preview.
    pub fn preview(
        &self,
        line: &LineMatch,
        i: usize,
        with: &str,
        preserve_case: bool,
    ) -> Option<String> {
        if line.long.is_empty() {
            return Some(self.replacement(&line.text, line.ranges.get(i)?, with, preserve_case));
        }
        let groups: Vec<Option<&str>> = (line.long.get(i)?.as_ref()?.iter())
            .map(Option::as_deref)
            .collect();
        Some(self.expanded(&groups, with, preserve_case))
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
                let (text, shown) = cut(line, &ranges);
                let long = if line.len() > MAX_LINE {
                    let groups = |range: &Range<usize>| {
                        let groups = self.groups(line, range).into_iter();
                        groups.map(|g| g.map(str::to_owned)).collect()
                    };
                    (ranges[..shown.len()].iter())
                        .map(|r| (r.len() <= MAX_PREVIEW).then(|| groups(r)))
                        .collect()
                } else {
                    Vec::new()
                };
                out.push(LineMatch {
                    line: number as u32,
                    column,
                    text,
                    ranges: shown,
                    mark: SavedMark::new(line),
                    count: ranges.len(),
                    long,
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

impl LineMatch {
    /// A line found another way than by a [`Matcher`]: `text` is the whole
    /// line, `ranges` what is marked in it.
    pub(crate) fn of(line: u32, column: u32, text: &str, ranges: Vec<Range<usize>>) -> Self {
        let (shown, marks) = match ranges.is_empty() {
            true => (shorten(text), Vec::new()),
            false => cut(text, &ranges),
        };
        Self {
            line,
            column,
            text: shown,
            ranges: marks,
            mark: SavedMark::new(text),
            count: ranges.len(),
            long: Vec::new(),
        }
    }
}

/// The start of `text`, as long as a line of the list may be.
pub(crate) fn shorten(text: &str) -> String {
    if text.len() <= MAX_LINE {
        return text.to_owned();
    }
    format!("{}{ELLIPSIS}", &text[..floor_boundary(text, MAX_LINE)])
}

/// The text of a file as it is searched; `None` when it is skipped: too
/// large, binary or unreadable.
pub(crate) fn searched_text(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if is_binary(&bytes) {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    // As the editor holds it, so `^` finds the first line's start.
    Some(text.strip_prefix(BOM).unwrap_or(&text).to_owned())
}

/// Searches one file for the matcher; `None` when the file is
/// skipped (too large, binary, unreadable) or has no match.
fn search_file(path: &Path, matcher: &Matcher) -> Option<Vec<LineMatch>> {
    let text = searched_text(path)?;
    let text = text.as_str();
    if !matcher.is_match(text) {
        return None;
    }
    let lines = matcher.lines(text);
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
    let (filter, base) = (options.filter.clone(), root.to_path_buf());
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .follow_links(false)
        .parents(false)
        .ignore(false)
        .git_ignore(hide)
        .git_exclude(hide)
        .git_global(hide)
        .require_git(false)
        .filter_entry(move |entry| {
            if entry.file_name() == ".git" {
                return false;
            }
            if entry.depth() == 0 || !entry.file_type().is_some_and(|t| t.is_dir()) {
                return true;
            }
            let rel = entry.path().strip_prefix(&base).unwrap_or(entry.path());
            filter.walks(rel)
        })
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
            let rel = entry.path().strip_prefix(root).unwrap_or(entry.path());
            if !options.filter.searches(rel) {
                return WalkState::Continue;
            }
            let Some(mut matches) = search_file(entry.path(), matcher) else {
                return WalkState::Continue;
            };
            let n: usize = matches.iter().map(|m| m.count).sum();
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
                    m.count = m.count.min(room);
                    m.ranges.truncate(room);
                    m.long.truncate(room);
                    room -= m.count;
                    true
                });
                truncated.store(true, Ordering::Relaxed);
            }
            found(FileResult {
                path: rel.to_path_buf(),
                matches,
            });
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

/// A folder that can be searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub root: PathBuf,
    /// "Use ignore files in search" of the folder.
    pub hide_ignored: bool,
}

/// What the user asked for in the fields of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub query: Query,
    /// "files to include" and "files to exclude".
    pub include: String,
    pub exclude: String,
    /// "Search only in Open Editors".
    pub open_only: bool,
    /// "Use Exclude Settings and Ignore Files".
    pub use_ignore: bool,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            query: Query::default(),
            include: String::new(),
            exclude: String::new(),
            open_only: false,
            use_ignore: true,
        }
    }
}

impl Request {
    /// What to search in `folders`; `open` are the files open in tabs, for
    /// `open_only`. `None` for an empty query. Err: a message for the
    /// summary line.
    pub fn plan(&self, folders: &[Folder], open: &[PathBuf]) -> Result<Option<Plan>, String> {
        if self.query.text.is_empty() {
            return Ok(None);
        }
        let matcher = self.query.matcher()?;
        let names: Vec<&str> = if folders.len() > 1 {
            folders.iter().map(|f| f.name.as_str()).collect()
        } else {
            Vec::new()
        };
        let filter = PathFilter::parse(&self.include, &self.exclude, &names)?;
        let folders = folders
            .iter()
            .filter_map(|folder| {
                let mut only = filter.folder(&folder.name)?;
                if self.open_only {
                    let files = open
                        .iter()
                        .filter_map(|p| p.strip_prefix(&folder.root).ok())
                        .map(Path::to_path_buf)
                        .collect();
                    only = only.only(files);
                }
                let options = SearchOptions {
                    hide_ignored: self.use_ignore && folder.hide_ignored,
                    limit: LIMIT,
                    filter: only,
                };
                Some((folder.name.clone(), folder.root.clone(), options))
            })
            .collect();
        Ok(Some(Plan { matcher, folders }))
    }

    /// The folders that "files to include" names as a whole (`./api`) out of
    /// `folders`, then its other patterns.
    pub(crate) fn included(&self, folders: &[&str]) -> (Vec<String>, Vec<&str>) {
        let (mut whole, mut patterns) = (Vec::new(), Vec::new());
        for item in split(&self.include) {
            let name = item
                .strip_prefix("./")
                .map(|n| unescape(n.trim_end_matches('/')));
            match name.filter(|n| folders.contains(&n.as_str())) {
                Some(name) => whole.push(name),
                None => patterns.push(item),
            }
        }
        (whole, patterns)
    }
}

/// A search ready to run.
#[derive(Debug, Clone)]
pub struct Plan {
    matcher: Matcher,
    /// Name, root and how each folder is searched.
    folders: Vec<(String, PathBuf, SearchOptions)>,
}

impl Plan {
    pub fn matcher(&self) -> &Matcher {
        &self.matcher
    }

    /// The folders searched: name and root.
    pub fn folders(&self) -> Vec<(String, PathBuf)> {
        let folders = self.folders.iter();
        folders.map(|(n, r, _)| (n.clone(), r.clone())).collect()
    }

    /// Whether ignored files are left out somewhere.
    pub fn skips_ignored(&self) -> bool {
        self.folders.iter().any(|(_, _, o)| o.hide_ignored)
    }

    /// Searches the folders one after the other, under one limit; `found`
    /// gets each file with the index of its folder.
    pub fn run(&self, cancel: &AtomicBool, found: &(dyn Fn(usize, FileResult) + Sync)) -> Outcome {
        let count = AtomicUsize::new(0);
        for (ix, (_, root, options)) in self.folders.iter().enumerate() {
            let push = |result: FileResult| found(ix, result);
            let outcome = search_folder(root, &self.matcher, options, cancel, &count, &push);
            if outcome.cancelled || outcome.truncated {
                return outcome;
            }
        }
        Outcome::default()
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
    #[allow(clippy::single_range_in_vec_init)]
    fn an_expression_matches_line_by_line_unless_it_names_a_line_break() {
        let regex = |text: &str| Query {
            regex: true,
            ..q(text)
        };
        let ranges = |query: Query, text: &str| query.matcher().unwrap().ranges(text);
        assert_eq!(ranges(regex("^b"), "ab\nbb\n"), [3..4]);
        assert_eq!(ranges(regex(r"\s+$"), "a  \n\n\nb \n"), [1..3, 7..8]);
        assert_eq!(ranges(regex(r"a\nb"), "a\nb"), [0..3]);
        assert_eq!(ranges(regex(r"a\\n"), "a\\n"), [0..3], "a typed backslash");
    }

    #[test]
    fn a_replacement_fills_in_groups_and_escapes() {
        let new = |pattern: &str, text: &str, with: &str| {
            let query = Query {
                regex: true,
                ..q(pattern)
            };
            let m = query.matcher().unwrap();
            m.replacement(text, &m.ranges(text)[0], with, false)
        };
        assert_eq!(new(r"get(\w+)\(\)", "x\ngetName()", "$1()"), "Name()");
        assert_eq!(new("(a)(b)?", "a", "[$2|$1|$0|$&|$$|$3]"), "[|a|a|a|$|$3]");
        assert_eq!(new("(a)", "a", "$12"), "a2", "only one group");
        assert_eq!(new("a", "a", r"\n\t\\n\q$"), "\n\t\\n\\q$");
        assert_eq!(new("^b$", "a\nb\nc", "đ$0"), "đb", "anchors see the line");
        // Plain text is taken as typed.
        let m = q("a").matcher().unwrap();
        assert_eq!(m.replacement("a", &(0..1), r"$0\n", false), r"$0\n");
    }

    #[test]
    fn preserve_case_follows_the_match() {
        for (old, new, kept) in [
            ("user", "Client", "client"),
            ("USER", "client", "CLIENT"),
            ("User", "client", "Client"),
            ("userId", "clientKey", "clientKey"),
            ("foo-Bar", "one-two", "one-Two"),
            ("FOO_bar", "one_two", "ONE_two"),
            ("foo-bar", "one", "one"),
            ("12", "ab", "ab"),
        ] {
            assert_eq!(keep_case(old, new), kept, "{old} -> {new}");
        }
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
    fn a_cut_line_counts_every_match_and_previews_those_it_shows() {
        let long = format!("ab {} ab", "x".repeat(500));
        let re = |text: &str| {
            Query {
                regex: true,
                ..q(text)
            }
            .matcher()
            .unwrap()
        };
        let m = re("^?(a)b");
        let line = m.lines(&long).pop().unwrap();
        assert_eq!((line.count, line.ranges.len(), line.long.len()), (2, 1, 1));
        assert_eq!(m.preview(&line, 0, "[$1]", false).unwrap(), "[a]");
        assert_eq!(m.preview(&line, 1, "[$1]", false), None);
        // The start of the line is known even where the text is cut.
        let m = re("(^b|b)");
        let line = m.lines(&format!("{}b", "x".repeat(500))).pop().unwrap();
        assert!(line.text.starts_with(ELLIPSIS));
        assert_eq!(m.preview(&line, 0, "<$1>", false).unwrap(), "<b>");
        // A match of over 1 KiB.
        let m = re("x+");
        let line = m.lines(&"x".repeat(1025)).pop().unwrap();
        assert_eq!(m.preview(&line, 0, "y", false), None);
        let line = m.lines(&"x".repeat(1024)).pop().unwrap();
        assert_eq!(m.preview(&line, 0, "y", false).unwrap(), "y");
    }

    #[test]
    fn a_line_is_marked_whole_without_its_ending() {
        let long = format!("ab{}", "x".repeat(500));
        let line = q("ab")
            .matcher()
            .unwrap()
            .lines(&format!("{long}\r\n"))
            .remove(0);
        assert!(!line.mark.is_modified(&long));
        assert!(line.mark.is_modified(&format!("{long}y")));
    }

    #[test]
    fn the_limit_cuts_inside_a_line() {
        let d = tempdir().unwrap();
        let text = format!("a a a\na{}a a a a", " ".repeat(500));
        put(d.path(), "f", text.as_bytes());
        for limit in [1, 3, 4, 6, 7] {
            let options = SearchOptions {
                limit,
                ..SearchOptions::default()
            };
            let (files, outcome) = run(d.path(), &q("a"), options);
            let count: usize = files[0].matches.iter().map(|m| m.count).sum();
            assert_eq!((count, outcome.truncated), (limit, true));
        }
    }

    #[test]
    fn a_byte_order_mark_is_not_part_of_the_first_line() {
        let d = tempdir().unwrap();
        put(d.path(), "f", "\u{feff}word\n".as_bytes());
        let query = Query {
            regex: true,
            ..q("^word")
        };
        let (files, _) = run(d.path(), &query, SearchOptions::default());
        assert_eq!(
            (files[0].matches[0].column, files[0].matches[0].line),
            (0, 0)
        );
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
            ..SearchOptions::default()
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

    fn filter(include: &str, exclude: &str) -> FolderFilter {
        PathFilter::parse(include, exclude, &[])
            .unwrap()
            .folder("proj")
            .unwrap()
    }

    fn searched(f: &FolderFilter, rel: &str) -> bool {
        f.searches(Path::new(rel))
    }

    #[test]
    fn include_patterns_match_like_vs_code() {
        let f = filter("*.rs", "");
        assert!(searched(&f, "a/b/c.rs"));
        assert!(!searched(&f, "c.toml"));
        let f = filter("src", "");
        assert!(searched(&f, "x/src/a.rs"));
        assert!(searched(&f, "src/a.rs"));
        assert!(!searched(&f, "x/srcs/a.rs"));
        let f = filter("src/ui", "");
        assert!(searched(&f, "x/src/ui/a.rs"));
        assert!(!searched(&f, "x/ui/a.rs"));
        let f = filter("./src", "");
        assert!(!searched(&f, "x/src/a.rs"));
        assert!(searched(&f, "src/a.rs"));
        let f = filter("*.{rs,toml}", "");
        assert!(searched(&f, "Cargo.toml"));
        assert!(searched(&f, "a/b.rs"));
        assert!(!searched(&f, "a.md"));
        let f = filter("src/", "");
        assert!(searched(&f, "src/a.rs"));
        let f = filter("A.rs", "");
        assert!(!searched(&f, "a.rs"));
        let f = filter("**/gen/*.rs", "");
        assert!(searched(&f, "a/gen/x.rs"));
        let f = filter("src/**/*.rs", "");
        assert!(searched(&f, "x/src/a/b/c.rs"));
        assert!(!searched(&f, "x/src/a/b/c.md"));
        let f = filter("*.r?", "");
        assert!(searched(&f, "a.rs"));
        let f = filter("[ab].rs", "");
        assert!(searched(&f, "b.rs"));
        assert!(!searched(&f, "c.rs"));
    }

    #[test]
    fn exclude_wins_and_fields_split_on_commas() {
        let f = filter("", "tests, *.lock");
        assert!(!searched(&f, "crates/a/tests/t.rs"));
        assert!(!searched(&f, "Cargo.lock"));
        assert!(searched(&f, "src/a.rs"));
        let f = filter("*.rs", "gen");
        assert!(!searched(&f, "gen/a.rs"));
        assert!(searched(&f, "src/a.rs"));
        let f = filter(" *.rs ,, *.toml ,", "");
        assert!(searched(&f, "a.rs") && searched(&f, "a.toml"));
        assert!(!searched(&f, "a.md"));
        let f = filter(" , ,", " ,");
        assert!(searched(&f, "anything.md"));
        let f = filter(r"a\,b", "");
        assert!(searched(&f, "x/a,b"));
        assert!(!searched(&f, "a"));
        let f = filter(r"\*.rs", "");
        assert!(searched(&f, "*.rs"));
        assert!(!searched(&f, "a.rs"));
    }

    #[test]
    fn an_invalid_pattern_names_its_field() {
        let e = PathFilter::parse("src/[a", "", &[]).unwrap_err();
        assert!(e.starts_with("files to include: `src/[a`: "), "{e}");
        let e = PathFilter::parse("", "*.{rs", &[]).unwrap_err();
        assert!(e.starts_with("files to exclude: `*.{rs`: "), "{e}");
    }

    #[test]
    fn a_folder_name_aims_a_pattern_at_one_folder() {
        let names = ["app", "lib"];
        let only_app = PathFilter::parse("./app", "", &names).unwrap();
        assert!(only_app.folder("lib").is_none());
        let app = only_app.folder("app").unwrap();
        assert!(searched(&app, "any/file.rs"));
        let sub = PathFilter::parse("./app/src/ui", "", &names).unwrap();
        assert!(sub.folder("lib").is_none());
        let app = sub.folder("app").unwrap();
        assert!(searched(&app, "src/ui/a.rs"));
        assert!(!searched(&app, "src/a.rs"));
        let both = PathFilter::parse("./src", "", &names).unwrap();
        assert!(searched(&both.folder("app").unwrap(), "src/a.rs"));
        assert!(searched(&both.folder("lib").unwrap(), "src/a.rs"));
        let not_lib = PathFilter::parse("", "./lib", &names).unwrap();
        assert!(not_lib.folder("lib").is_none());
        assert!(not_lib.folder("app").is_some());
    }

    #[test]
    fn anchored_includes_limit_the_walk() {
        let f = filter("./src/ui", "");
        assert!(f.walks(Path::new("src")));
        assert!(f.walks(Path::new("src/ui")));
        assert!(f.walks(Path::new("src/ui/w")));
        assert!(!f.walks(Path::new("docs")));
        assert!(!f.walks(Path::new("src/other")));
        let f = filter("./src/ui, *.md", "");
        assert!(f.walks(Path::new("docs")));
        let f = filter("", "target");
        assert!(!f.walks(Path::new("target")));
        assert!(!f.walks(Path::new("a/target")));
        assert!(f.walks(Path::new("src")));
        let open: HashSet<PathBuf> = [PathBuf::from("src/a.rs")].into();
        let f = filter("", "").only(open);
        assert!(f.walks(Path::new("src")));
        assert!(!f.walks(Path::new("docs")));
        assert!(searched(&f, "src/a.rs"));
        assert!(!searched(&f, "src/b.rs"));
    }

    #[test]
    fn the_walk_skips_what_the_filter_leaves_out() {
        let d = tempdir().unwrap();
        put(d.path(), ".gitignore", b"*.log\n");
        put(d.path(), "src/ui/a.rs", b"refund\n");
        put(d.path(), "src/ui/x.log", b"refund\n");
        put(d.path(), "src/b.rs", b"refund\n");
        put(d.path(), "target/c.rs", b"refund\n");
        put(d.path(), "gen/d.rs", b"refund\n");
        let with = |include: &str, exclude: &str| SearchOptions {
            filter: filter(include, exclude),
            ..SearchOptions::default()
        };
        let (files, _) = run(d.path(), &q("refund"), with("./src/ui", ""));
        assert_eq!(paths(&files), vec!["src/ui/a.rs"]);
        let (files, _) = run(d.path(), &q("refund"), with("*.rs", "target, gen"));
        assert_eq!(paths(&files), vec!["src/b.rs", "src/ui/a.rs"]);
        let (files, _) = run(d.path(), &q("refund"), with("./src", "ui"));
        assert_eq!(paths(&files), vec!["src/b.rs"]);
    }

    #[test]
    fn find_in_folder_text_escapes_glob_characters() {
        assert_eq!(folder_include(None, Path::new("src/ui")), "./src/ui");
        assert_eq!(
            folder_include(Some("app"), Path::new("src/ui")),
            "./app/src/ui"
        );
        assert_eq!(folder_include(Some("app"), Path::new("")), "./app");
        assert_eq!(folder_include(None, Path::new("")), "");
        assert_eq!(folder_include(None, Path::new("a,b/[x]")), r"./a\,b/\[x\]");
        // What it writes finds that folder and nothing else.
        let text = folder_include(None, Path::new("a,b/[x]"));
        let f = filter(&text, "");
        assert!(searched(&f, "a,b/[x]/f.rs"));
        assert!(!searched(&f, "a,b/x/f.rs"));
        let names = ["my{app}", "lib"];
        let text = folder_include(Some("my{app}"), Path::new("src"));
        let parsed = PathFilter::parse(&text, "", &names).unwrap();
        assert!(parsed.folder("lib").is_none());
        assert!(searched(&parsed.folder("my{app}").unwrap(), "src/a.rs"));
    }

    #[test]
    fn the_result_tree_lists_directories_first_and_compresses_chains() {
        let paths = [
            "z.rs",
            "src/ui/b.rs",
            "src/ui/a.rs",
            "docs/c.md",
            "crates/x/src/lib.rs",
            "src/main.rs",
        ];
        let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
        let dir = |rel: &str, label: &str, depth| TreeNode::Dir {
            rel: PathBuf::from(rel),
            label: label.into(),
            depth,
        };
        let file = |index, depth| TreeNode::File { index, depth };
        assert_eq!(
            result_tree(&paths),
            vec![
                dir("crates/x/src", "crates/x/src", 0),
                file(4, 1),
                dir("docs", "docs", 0),
                file(3, 1),
                dir("src", "src", 0),
                dir("src/ui", "ui", 1),
                file(2, 2),
                file(1, 2),
                file(5, 1),
                file(0, 0),
            ]
        );
        assert_eq!(
            result_tree(&[Path::new("a/b/c.rs")]),
            vec![dir("a/b", "a/b", 0), file(0, 1)]
        );
        assert!(result_tree(&[]).is_empty());
    }

    #[test]
    fn the_seed_is_the_selection_or_the_word_at_the_cursor() {
        let text = "let parse_args = 1";
        assert_eq!(seed(text, 4..14, false).as_deref(), Some("parse_args"));
        assert_eq!(seed(text, 6..6, false).as_deref(), Some("parse_args"));
        assert_eq!(seed(text, 14..14, false).as_deref(), Some("parse_args"));
        assert_eq!(seed("a.b", 0..3, true).as_deref(), Some(r"a\.b"));
        assert_eq!(seed("a\nb", 0..3, false), None);
        assert_eq!(seed("a  b", 2..2, false), None);
        let long = "x".repeat(MAX_SEED + 1);
        assert_eq!(seed(&long, 0..long.len(), false), None);
        assert_eq!(seed("é", 1..1, false), None);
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

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn an_exclude_and_find_in_folder_keep_the_search_fast() {
        let d = tempdir().unwrap();
        for i in 0..100_000 {
            let dir = d.path().join(format!("d{}", i / 1000));
            if i % 1000 == 0 {
                fs::create_dir_all(&dir).unwrap();
            }
            fs::write(dir.join(format!("f{i}.rs")), "fn refund() {}\n").unwrap();
        }
        for i in 0..5_000 {
            put(d.path(), &format!("target/t{i}.rs"), b"fn refund() {}\n");
        }
        let m = q("refund").matcher().unwrap();
        let time = |include: &str, exclude: &str| {
            let options = SearchOptions {
                filter: filter(include, exclude),
                limit: usize::MAX,
                ..SearchOptions::default()
            };
            let first = Mutex::new(None);
            let start = std::time::Instant::now();
            search_folder(
                d.path(),
                &m,
                &options,
                &AtomicBool::new(false),
                &AtomicUsize::new(0),
                &|_| {
                    first.lock().unwrap().get_or_insert_with(|| start.elapsed());
                },
            );
            (first.into_inner().unwrap().unwrap(), start.elapsed())
        };
        let (first, whole) = time("", "target");
        let (_, narrowed) = time("./d5", "");
        eprintln!("exclude: first {first:?}, all {whole:?}; ./d5: all {narrowed:?}");
        assert!(first.as_millis() < 1000, "first result after {first:?}");
        assert!(narrowed < whole, "{narrowed:?} vs {whole:?}");
    }

    fn folder(name: &str, root: &Path) -> Folder {
        Folder {
            name: name.into(),
            root: root.join(name),
            hide_ignored: true,
        }
    }

    fn planned(plan: &Plan) -> (Vec<String>, Outcome) {
        let out = Mutex::new(Vec::new());
        let outcome = plan.run(&AtomicBool::new(false), &|ix, r| {
            let path = r.path.to_string_lossy().replace('\\', "/");
            out.lock().unwrap().push(format!("{ix}:{path}"));
        });
        let mut files = out.into_inner().unwrap();
        files.sort();
        (files, outcome)
    }

    #[test]
    fn a_request_says_what_is_searched() {
        let d = tempdir().unwrap();
        put(d.path(), "api/a.rs", b"needle");
        put(d.path(), "api/b.txt", b"needle");
        put(d.path(), "api/.gitignore", b"c.rs");
        put(d.path(), "api/c.rs", b"needle");
        put(d.path(), "web/a.rs", b"needle");
        let folders = [folder("api", d.path()), folder("web", d.path())];
        let ask = |change: &dyn Fn(&mut Request)| {
            let mut request = Request {
                query: q("needle"),
                ..Request::default()
            };
            change(&mut request);
            request.plan(&folders, &[d.path().join("web/a.rs")])
        };
        let files = |change: &dyn Fn(&mut Request)| planned(&ask(change).unwrap().unwrap()).0;

        let all = ask(&|_| {}).unwrap().unwrap();
        assert_eq!(planned(&all).0, ["0:a.rs", "0:b.txt", "1:a.rs"]);
        assert!(all.skips_ignored());
        assert_eq!(files(&|r| r.exclude = "*.txt".into()), ["0:a.rs", "1:a.rs"]);
        assert_eq!(files(&|r| r.open_only = true), ["1:a.rs"]);
        let ignored = ask(&|r| r.use_ignore = false).unwrap().unwrap();
        assert_eq!(planned(&ignored).0.len(), 4);
        assert!(!ignored.skips_ignored());
        // A folder that is not searched is not counted.
        let web = ask(&|r| r.include = "./web".into()).unwrap().unwrap();
        assert_eq!(web.folders(), [("web".into(), d.path().join("web"))]);
        assert_eq!(planned(&web).0, ["0:a.rs"]);

        assert!(ask(&|r| r.query.text.clear()).unwrap().is_none());
        let wrong = |r: &mut Request| (r.query.text, r.query.regex) = ("(".into(), true);
        assert!(ask(&wrong).is_err());
        assert!(ask(&|r| r.include = "[".into()).is_err());
        let cancelled = all.run(&AtomicBool::new(true), &|_, _| panic!("cancelled"));
        assert!(cancelled.cancelled);
    }

    #[test]
    fn the_folders_of_a_request_share_one_limit() {
        let d = tempdir().unwrap();
        put(d.path(), "api/a", "x\n".repeat(LIMIT - 1).as_bytes());
        put(d.path(), "web/a", b"x x x");
        let request = Request {
            query: q("x"),
            ..Request::default()
        };
        let folders = [folder("api", d.path()), folder("web", d.path())];
        let plan = request.plan(&folders, &[]).unwrap().unwrap();
        let count = AtomicUsize::new(0);
        let outcome = plan.run(&AtomicBool::new(false), &|_, r| {
            let n = r.matches.iter().map(|m| m.count).sum();
            count.fetch_add(n, Ordering::SeqCst);
        });
        assert!(outcome.truncated);
        assert_eq!(count.into_inner(), LIMIT);
    }
}
