//! What the command palette knows without a window (`specs/008-command-palette`):
//! the query and its prefix, how well a name matches it, the order of the
//! results, the items opened recently and how a key binding reads.
//!
//! Items reach this module as plain strings and paths; sessions, files,
//! symbols and commands are turned into [`Candidate`]s by the caller.

use std::path::PathBuf;

/// The most results a group keeps.
pub const GROUP_LIMIT: usize = 50;
/// The most recently opened items kept per workspace.
pub const PALETTE_RECENT_LIMIT: usize = 10;

/// Which groups a query may show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    /// The query starts with `>`.
    Commands,
    /// The query starts with `@`.
    Symbols,
    /// Go to file: no prefix leads here.
    Files,
}

impl Scope {
    pub fn allows(self, group: Group) -> bool {
        match self {
            Scope::All => true,
            Scope::Commands => group == Group::Commands,
            Scope::Symbols => group == Group::Symbols,
            Scope::Files => group == Group::Files,
        }
    }
}

/// A group of results, declared in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Sessions,
    Files,
    Symbols,
    Commands,
}

/// What the user typed, split into its prefix and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub scope: Scope,
    /// The text after the prefix, trimmed. Empty means "show recents",
    /// except in [`Scope::Commands`], where it means "all commands".
    pub text: String,
}

impl Query {
    pub fn parse(input: &str) -> Self {
        let input = input.trim_start();
        let (scope, rest) = if let Some(rest) = input.strip_prefix('>') {
            (Scope::Commands, rest)
        } else if let Some(rest) = input.strip_prefix('@') {
            (Scope::Symbols, rest)
        } else {
            (Scope::All, input)
        };
        Self {
            scope,
            text: rest.trim().to_owned(),
        }
    }
}

/// The identity of an item: what the highlight follows and what recents
/// store.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ItemKey {
    Session(String),
    /// `folder` is the folder's absolute path; `path` is relative to it.
    File {
        folder: PathBuf,
        path: PathBuf,
    },
    /// `path` is absolute; `line` starts at 1.
    Symbol {
        path: PathBuf,
        line: u32,
        name: String,
    },
    Command(String),
}

const SEP: char = '\0';

impl ItemKey {
    pub fn group(&self) -> Group {
        match self {
            ItemKey::Session(_) => Group::Sessions,
            ItemKey::File { .. } => Group::Files,
            ItemKey::Symbol { .. } => Group::Symbols,
            ItemKey::Command(_) => Group::Commands,
        }
    }

    /// The stored form; `None` for a path that is not valid UTF-8, which is
    /// then not remembered.
    pub fn to_text(&self) -> Option<String> {
        Some(match self {
            ItemKey::Session(id) => format!("session:{id}"),
            ItemKey::File { folder, path } => {
                format!("file:{}{SEP}{}", folder.to_str()?, path.to_str()?)
            }
            ItemKey::Symbol { path, line, name } => {
                format!("symbol:{}{SEP}{line}{SEP}{name}", path.to_str()?)
            }
            ItemKey::Command(id) => format!("command:{id}"),
        })
    }

    pub fn from_text(text: &str) -> Option<Self> {
        let (kind, rest) = text.split_once(':')?;
        match kind {
            "session" => Some(ItemKey::Session(rest.to_owned())),
            "command" => Some(ItemKey::Command(rest.to_owned())),
            "file" => {
                let (folder, path) = rest.split_once(SEP)?;
                Some(ItemKey::File {
                    folder: folder.into(),
                    path: path.into(),
                })
            }
            "symbol" => {
                let mut parts = rest.splitn(3, SEP);
                let path = parts.next()?.into();
                let line = parts.next()?.parse().ok()?;
                let name = parts.next()?.to_owned();
                Some(ItemKey::Symbol { path, line, name })
            }
            _ => None,
        }
    }
}

/// What is matched against the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: ItemKey,
    /// The session title, the folder-relative path, the symbol name or the
    /// command name.
    pub text: String,
    /// Byte offset of the file name in `text`; 0 for other kinds, whose
    /// whole text counts as the name.
    pub name_start: usize,
}

/// One result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    pub group: Group,
    pub key: ItemKey,
    pub score: i32,
}

const MATCH: i32 = 16;
const CONSECUTIVE: i32 = 12;
const WORD_START: i32 = 10;
const IN_NAME: i32 = 6;

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn is_word_start(chars: &[char], i: usize) -> bool {
    let Some(&prev) = i.checked_sub(1).and_then(|p| chars.get(p)) else {
        return true;
    };
    matches!(prev, '/' | '\\' | '_' | '-' | '.' | ' ' | ':')
        || (prev.is_lowercase() && chars[i].is_uppercase())
}

/// How well `query` matches the candidate: `None` unless every character of
/// the query (whitespace aside) appears in order, case ignored (R3).
pub fn score(query: &str, candidate: &Candidate) -> Option<i32> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(lower)
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let chars: Vec<char> = candidate.text.chars().collect();
    let folded: Vec<char> = chars.iter().copied().map(lower).collect();

    // The leftmost complete match ends at `end`…
    let mut qi = 0;
    let mut end = 0;
    for (i, &c) in folded.iter().enumerate() {
        if c == query[qi] {
            qi += 1;
            if qi == query.len() {
                end = i;
                break;
            }
        }
    }
    if qi < query.len() {
        return None;
    }
    // …and scanning back from there gives the shortest window.
    let mut qi = query.len();
    let mut start = end;
    for i in (0..=end).rev() {
        if folded[i] == query[qi - 1] {
            qi -= 1;
            if qi == 0 {
                start = i;
                break;
            }
        }
    }

    let name_start = candidate.text[..candidate.name_start.min(candidate.text.len())]
        .chars()
        .count();
    let mut total = 0;
    let mut qi = 0;
    let mut previous: Option<usize> = None;
    for (i, &c) in folded.iter().enumerate().take(end + 1).skip(start) {
        if qi < query.len() && c == query[qi] {
            total += MATCH;
            if previous == Some(i.wrapping_sub(1)) {
                total += CONSECUTIVE;
            }
            if is_word_start(&chars, i) {
                total += WORD_START;
            }
            if i >= name_start {
                total += IN_NAME;
            }
            previous = Some(i);
            qi += 1;
        }
    }
    let gaps = (end - start + 1 - query.len()) as i32;
    Some(total - gaps)
}

/// The results of `query` over `sources`: the groups the scope allows, each
/// with its best [`GROUP_LIMIT`], best first, ties going to the shorter
/// then the alphabetically first text; the groups in display order. Sources
/// of the same group (files arrive in batches) are ranked together. An
/// empty query keeps the sources' own order.
pub fn rank(query: &Query, sources: &[(Group, &[Candidate])]) -> Vec<Ranked> {
    let mut groups: Vec<Group> = sources
        .iter()
        .map(|(group, _)| *group)
        .filter(|group| query.scope.allows(*group))
        .collect();
    groups.sort();
    groups.dedup();
    let mut out = Vec::new();
    for group in groups {
        let mut scored: Vec<(i32, &Candidate)> = sources
            .iter()
            .filter(|(g, _)| *g == group)
            .flat_map(|(_, candidates)| candidates.iter())
            .filter_map(|c| score(&query.text, c).map(|s| (s, c)))
            .collect();
        if !query.text.is_empty() {
            scored.sort_by(|(sa, a), (sb, b)| {
                sb.cmp(sa)
                    .then(a.text.len().cmp(&b.text.len()))
                    .then_with(|| a.text.cmp(&b.text))
            });
        }
        out.extend(scored.into_iter().take(GROUP_LIMIT).map(|(s, c)| Ranked {
            group,
            key: c.key.clone(),
            score: s,
        }));
    }
    out
}

/// What an empty query shows: the recent items (newest first) that the
/// scope allows and that still exist, grouped in display order.
pub fn recent_order(
    scope: Scope,
    recents: &[ItemKey],
    available: impl Fn(&ItemKey) -> bool,
) -> Vec<Ranked> {
    let mut out: Vec<Ranked> = recents
        .iter()
        .filter(|key| scope.allows(key.group()) && available(key))
        .map(|key| Ranked {
            group: key.group(),
            key: key.clone(),
            score: 0,
        })
        .collect();
    out.sort_by_key(|r| r.group); // stable: newest first within a group
    out
}

/// A key binding as the design writes it: `cmd-,` reads `Ctrl ,`,
/// `ctrl-shift-f` reads `Ctrl Shift F` (R7).
pub fn binding_label(keystrokes: &str) -> String {
    keystrokes
        .split_whitespace()
        .map(keystroke_label)
        .collect::<Vec<_>>()
        .join(" ")
}

fn keystroke_label(keystroke: &str) -> String {
    let (modifiers, key) = match keystroke.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None if keystroke == "-" => ("", "-"),
        None => keystroke.rsplit_once('-').unwrap_or(("", keystroke)),
    };
    let (mut ctrl, mut alt, mut shift, mut function) = (false, false, false, false);
    for m in modifiers.split('-') {
        match m {
            "cmd" | "ctrl" | "super" | "win" | "secondary" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "fn" => function = true,
            _ => {}
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for (on, name) in [
        (ctrl, "Ctrl"),
        (alt, "Alt"),
        (shift, "Shift"),
        (function, "Fn"),
    ] {
        if on {
            parts.push(name.into());
        }
    }
    parts.push(key_label(key));
    parts.join(" ")
}

fn key_label(key: &str) -> String {
    match key {
        "escape" => "Esc".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        _ => {
            let mut chars = key.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => String::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(text: &str) -> Candidate {
        Candidate {
            key: ItemKey::Command(text.into()),
            text: text.into(),
            name_start: 0,
        }
    }

    fn file(path: &str) -> Candidate {
        Candidate {
            key: ItemKey::File {
                folder: "/w".into(),
                path: path.into(),
            },
            text: path.into(),
            name_start: path.rfind('/').map_or(0, |i| i + 1),
        }
    }

    #[test]
    fn the_files_scope_keeps_only_files() {
        let groups = [
            Group::Sessions,
            Group::Files,
            Group::Symbols,
            Group::Commands,
        ];
        let allowed: Vec<_> = groups
            .into_iter()
            .filter(|g| Scope::Files.allows(*g))
            .collect();
        assert_eq!(allowed, [Group::Files]);
    }

    #[test]
    fn queries_parse_their_prefix() {
        let q = Query::parse("refund");
        assert_eq!((q.scope, q.text.as_str()), (Scope::All, "refund"));
        let q = Query::parse(">  ref ");
        assert_eq!((q.scope, q.text.as_str()), (Scope::Commands, "ref"));
        let q = Query::parse("@ref");
        assert_eq!((q.scope, q.text.as_str()), (Scope::Symbols, "ref"));
        let q = Query::parse("  ");
        assert_eq!((q.scope, q.text.as_str()), (Scope::All, ""));
        let q = Query::parse(">");
        assert_eq!((q.scope, q.text.as_str()), (Scope::Commands, ""));
    }

    #[test]
    fn item_keys_round_trip_through_text() {
        let keys = [
            ItemKey::Session("s-1".into()),
            ItemKey::File {
                folder: "/home/me/my api".into(),
                path: "src/a b.rs".into(),
            },
            ItemKey::Symbol {
                path: "/w/orders.rs".into(),
                line: 11,
                name: "refund_order".into(),
            },
            ItemKey::Command("app.open_settings".into()),
        ];
        for key in keys {
            let text = key.to_text().unwrap();
            assert_eq!(ItemKey::from_text(&text), Some(key));
        }
        assert_eq!(ItemKey::from_text("nope"), None);
        assert_eq!(ItemKey::from_text("symbol:/a\0x\0n"), None);
    }

    #[test]
    fn matching_is_in_order_and_ignores_case() {
        assert!(score("nss", &cand("New session")).is_some());
        assert!(score("NEW", &cand("new session")).is_some());
        assert!(score("new sess", &cand("New session")).is_some());
        assert!(score("sn", &cand("New session")).is_some());
        assert!(score("ssx", &cand("New session")).is_none());
        assert!(score("wen", &cand("New")).is_none());
    }

    #[test]
    fn word_starts_beat_mid_word_matches() {
        let a = score("gs", &cand("git_status")).unwrap();
        let b = score("gs", &cand("bugs")).unwrap();
        assert!(a > b, "{a} vs {b}");
    }

    #[test]
    fn matches_in_the_file_name_rank_first() {
        let q = Query::parse("refund");
        let files = [file("src/refunds_old/mod.rs"), file("tests/refund.rs")];
        let ranked = rank(&q, &[(Group::Files, &files)]);
        assert_eq!(ranked[0].key, files[1].key);
    }

    #[test]
    fn ties_go_to_the_shorter_then_alphabetical() {
        let q = Query::parse("ab");
        let c = [cand("abz"), cand("ab"), cand("aby")];
        let ranked: Vec<_> = rank(&q, &[(Group::Commands, &c)])
            .into_iter()
            .map(|r| r.key)
            .collect();
        assert_eq!(
            ranked,
            [c[1].key.clone(), c[2].key.clone(), c[0].key.clone()]
        );
    }

    #[test]
    fn groups_come_in_order_capped_and_scoped() {
        let many: Vec<_> = (0..80).map(|i| file(&format!("f{i}.rs"))).collect();
        let sessions = [cand("fix")];
        let commands = [cand("find")];
        let sources: [(Group, &[Candidate]); 3] = [
            (Group::Commands, &commands),
            (Group::Files, &many),
            (Group::Sessions, &sessions),
        ];
        let ranked = rank(&Query::parse("f"), &sources);
        assert_eq!(ranked.len(), 1 + GROUP_LIMIT + 1);
        assert_eq!(ranked[0].group, Group::Sessions);
        assert_eq!(ranked[1].group, Group::Files);
        assert_eq!(ranked.last().unwrap().group, Group::Commands);

        let ranked = rank(&Query::parse(">f"), &sources);
        assert!(ranked.iter().all(|r| r.group == Group::Commands));
        assert_eq!(rank(&Query::parse("@f"), &sources), []);
    }

    #[test]
    fn batches_of_one_group_are_ranked_together() {
        let first = [file("src/other.rs"), file("x/refund_old.rs")];
        let second = [file("tests/refund.rs")];
        let sources: [(Group, &[Candidate]); 2] = [(Group::Files, &first), (Group::Files, &second)];
        let ranked = rank(&Query::parse("refund"), &sources);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].key, second[0].key);
    }

    #[test]
    fn an_empty_query_keeps_the_source_order() {
        let c = [cand("b"), cand("a")];
        let ranked = rank(&Query::parse(">"), &[(Group::Commands, &c)]);
        assert_eq!(ranked[0].key, c[0].key);
        assert_eq!(ranked[1].key, c[1].key);
    }

    #[test]
    fn recents_keep_their_order_within_groups_and_skip_the_missing() {
        let recents = [
            ItemKey::Command("c1".into()),
            ItemKey::Session("gone".into()),
            ItemKey::Session("s1".into()),
            ItemKey::Command("c2".into()),
        ];
        let order = recent_order(Scope::All, &recents, |k| k != &recents[1]);
        let keys: Vec<_> = order.iter().map(|r| r.key.clone()).collect();
        assert_eq!(
            keys,
            [recents[2].clone(), recents[0].clone(), recents[3].clone()]
        );
        let order = recent_order(Scope::Commands, &recents, |_| true);
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn bindings_read_as_the_design_writes_them() {
        assert_eq!(binding_label("cmd-,"), "Ctrl ,");
        assert_eq!(binding_label("ctrl-k"), "Ctrl K");
        assert_eq!(binding_label("ctrl-shift-f"), "Ctrl Shift F");
        assert_eq!(binding_label("alt-enter"), "Alt Enter");
        assert_eq!(binding_label("cmd-shift-p"), "Ctrl Shift P");
        assert_eq!(binding_label("ctrl--"), "Ctrl -");
        assert_eq!(binding_label("cmd-k cmd-s"), "Ctrl K Ctrl S");
        assert_eq!(binding_label("f4"), "F4");
    }

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn ranking_100_000_paths_fits_the_keystroke_budget() {
        let files: Vec<_> = (0..100_000)
            .map(|i| {
                file(&format!(
                    "crate{}/src/module{}/file_{i}.rs",
                    i % 40,
                    i % 300
                ))
            })
            .collect();
        for query in ["refund", "f12345", "c3/m7", "zzz"] {
            let start = std::time::Instant::now();
            let ranked = rank(&Query::parse(query), &[(Group::Files, &files)]);
            let took = start.elapsed();
            eprintln!("{query}: {} results in {took:?}", ranked.len());
            assert!(took.as_millis() < 200, "{query} took {took:?}");
        }
    }
}
