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

/// Which quick pick the user opened: Ctrl P, Ctrl Shift P, Ctrl R or
/// Ctrl T.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Files,
    Commands,
    Recent,
    /// "Go to Symbol in Workspace…" (`019` US10 s2).
    WorkspaceSymbols,
}

/// What a query searches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// No prefix: sessions and files together.
    Files,
    /// `>`.
    Commands,
    /// `#`.
    Sessions,
    /// `@`: the symbols of the active editor.
    Symbols,
    /// `:`: goes to a line of the active file; no results.
    Line,
    /// `%`: hands the text to the Search view.
    Text,
    /// `?`: lists the modes.
    Help,
    /// Recent mode: folders and workspaces, which are not palette items.
    Recent,
    /// Workspace symbols mode: the whole input is asked of the language
    /// servers; no prefix.
    WorkspaceSymbols,
}

impl Scope {
    pub fn allows(self, group: Group) -> bool {
        match self {
            Scope::Files => matches!(group, Group::Sessions | Group::Files),
            Scope::Commands => group == Group::Commands,
            Scope::Sessions => group == Group::Sessions,
            Scope::Symbols | Scope::WorkspaceSymbols => group == Group::Symbols,
            Scope::Line | Scope::Text | Scope::Help | Scope::Recent => false,
        }
    }
}

/// A group of results, declared in display order (it breaks ties).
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
    /// In [`Mode::Files`] the first character picks the scope; in
    /// [`Mode::Commands`] a leading `>` is dropped; in [`Mode::Recent`] the
    /// whole input is the text.
    pub fn parse(mode: Mode, input: &str) -> Self {
        let input = input.trim_start();
        let (scope, rest) = match mode {
            Mode::Recent => (Scope::Recent, input),
            Mode::WorkspaceSymbols => (Scope::WorkspaceSymbols, input),
            Mode::Commands => (Scope::Commands, input.strip_prefix('>').unwrap_or(input)),
            Mode::Files => match input.chars().next() {
                Some('>') => (Scope::Commands, &input[1..]),
                Some('%') => (Scope::Text, &input[1..]),
                Some('#') => (Scope::Sessions, &input[1..]),
                Some('@') => (Scope::Symbols, &input[1..]),
                Some(':') => (Scope::Line, &input[1..]),
                Some('?') => (Scope::Help, &input[1..]),
                _ => (Scope::Files, input),
            },
        };
        Self {
            scope,
            text: rest.trim().to_owned(),
        }
    }
}

/// The line and column of a [`Scope::Line`] text, counted from 1: "42" is
/// column 1 of line 42, "42:7" column 7. `None` for anything else and for
/// zero. A number too large counts as the largest.
pub fn parse_line(text: &str) -> Option<(u32, u32)> {
    let number = |text: &str| {
        let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let number = digits.then(|| text.parse().unwrap_or(u32::MAX))?;
        (number > 0).then_some(number)
    };
    match text.split_once(':') {
        Some((line, column)) => Some((number(line)?, number(column)?)),
        None => Some((number(text)?, 1)),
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

/// How well `query` matches plain `text`, as [`score`] does a candidate.
pub fn score_text(query: &str, text: &str) -> Option<i32> {
    score(
        query,
        &Candidate {
            key: ItemKey::Command(String::new()),
            text: text.to_owned(),
            name_start: 0,
        },
    )
}

/// The results of `query` over `sources`: the groups the scope allows, each
/// with its best [`GROUP_LIMIT`], best first, ties going to the shorter
/// then the alphabetically first text. Sources of the same group (files
/// arrive in batches) are ranked together. An empty query keeps the sources'
/// own order. Groups come in display order, except that sessions and files
/// typed for without a prefix are merged by score, a session first on equal
/// scores (R14).
pub fn rank(query: &Query, sources: &[(Group, &[Candidate])]) -> Vec<Ranked> {
    let mut groups: Vec<Group> = sources
        .iter()
        .map(|(group, _)| *group)
        .filter(|group| query.scope.allows(*group))
        .collect();
    groups.sort();
    groups.dedup();
    let merge = query.scope == Scope::Files && !query.text.is_empty();
    let mut kept: Vec<(Group, i32, &Candidate)> = Vec::new();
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
        kept.extend(
            scored
                .into_iter()
                .take(GROUP_LIMIT)
                .map(|(s, c)| (group, s, c)),
        );
    }
    if merge {
        kept.sort_by(|(ga, sa, a), (gb, sb, b)| {
            sb.cmp(sa)
                .then(ga.cmp(gb))
                .then(a.text.len().cmp(&b.text.len()))
                .then_with(|| a.text.cmp(&b.text))
        });
    }
    kept.into_iter()
        .map(|(group, score, c)| Ranked {
            group,
            key: c.key.clone(),
            score,
        })
        .collect()
}

/// What an empty query shows: the recent items (newest first, kinds mixed)
/// that the scope allows and that still exist.
pub fn recent_order(
    scope: Scope,
    recents: &[ItemKey],
    available: impl Fn(&ItemKey) -> bool,
) -> Vec<Ranked> {
    recents
        .iter()
        .filter(|key| scope.allows(key.group()) && available(key))
        .map(|key| Ranked {
            group: key.group(),
            key: key.clone(),
            score: 0,
        })
        .collect()
}

/// The commands of an empty `>` query: the recently used ones that are still
/// in `all` (newest first), then the rest in `all`'s order.
pub fn command_order(recents: &[ItemKey], all: &[ItemKey]) -> Vec<ItemKey> {
    let mut out: Vec<ItemKey> = Vec::with_capacity(all.len());
    for key in recents {
        if matches!(key, ItemKey::Command(_)) && all.contains(key) && !out.contains(key) {
            out.push(key.clone());
        }
    }
    for key in all {
        if !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}

/// A key binding as the design writes it: `cmd-,` reads `Ctrl ,`,
/// `ctrl-shift-f` reads `Ctrl Shift F` (R7). On macOS the modifiers are its
/// symbols: `⌘ ,`, `⌃ ⇧ F` (`017` FR-005).
pub fn binding_label(keystrokes: &str) -> String {
    label_for(keystrokes, cfg!(target_os = "macos"))
}

fn label_for(keystrokes: &str, mac: bool) -> String {
    keystrokes
        .split_whitespace()
        .map(|keystroke| keystroke_label(keystroke, mac))
        .collect::<Vec<_>>()
        .join(" ")
}

fn keystroke_label(keystroke: &str, mac: bool) -> String {
    let (modifiers, key) = match keystroke.strip_suffix("--") {
        Some(mods) => (mods, "-"),
        None if keystroke == "-" => ("", "-"),
        None => keystroke.rsplit_once('-').unwrap_or(("", keystroke)),
    };
    let (mut ctrl, mut alt, mut shift, mut cmd, mut function) = (false, false, false, false, false);
    for m in modifiers.split('-') {
        match m {
            "cmd" | "super" | "win" | "secondary" if mac => cmd = true,
            "cmd" | "ctrl" | "super" | "win" | "secondary" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            "fn" => function = true,
            _ => {}
        }
    }
    let mut parts: Vec<String> = Vec::new();
    for (on, name) in [
        (ctrl, if mac { "⌃" } else { "Ctrl" }),
        (alt, if mac { "⌥" } else { "Alt" }),
        (shift, if mac { "⇧" } else { "Shift" }),
        (cmd, "⌘"),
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

    fn cand_in(group: Group, text: &str) -> Candidate {
        let key = match group {
            Group::Sessions => ItemKey::Session(text.into()),
            _ => ItemKey::Command(text.into()),
        };
        Candidate {
            key,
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

    fn q(input: &str) -> Query {
        Query::parse(Mode::Files, input)
    }

    #[test]
    fn the_files_scope_keeps_sessions_and_files() {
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
        assert_eq!(allowed, [Group::Sessions, Group::Files]);
        assert!(groups.into_iter().all(|g| !Scope::Text.allows(g)));
    }

    #[test]
    fn a_line_and_a_column_count_from_one() {
        assert_eq!(parse_line("42"), Some((42, 1)));
        assert_eq!(parse_line("42:7"), Some((42, 7)));
        assert_eq!(parse_line("99999999999"), Some((u32::MAX, 1)));
        for text in ["", "0", "x", "4x", "+4", "4:0", "4:x", ":7", "4:7:1"] {
            assert_eq!(parse_line(text), None, "{text}");
        }
        assert!(!Scope::Line.allows(Group::Files));
    }

    #[test]
    fn queries_parse_their_prefix_in_files_mode() {
        let parsed = |input: &str| {
            let query = q(input);
            (query.scope, query.text)
        };
        assert_eq!(parsed("refund"), (Scope::Files, "refund".into()));
        assert_eq!(parsed(">  ref "), (Scope::Commands, "ref".into()));
        assert_eq!(parsed("@ref"), (Scope::Symbols, "ref".into()));
        assert_eq!(parsed("%x"), (Scope::Text, "x".into()));
        let ws = Query::parse(Mode::WorkspaceSymbols, " >Refund ");
        assert_eq!(
            (ws.scope, ws.text.as_str()),
            (Scope::WorkspaceSymbols, ">Refund")
        );
        assert!(Scope::WorkspaceSymbols.allows(Group::Symbols));
        assert!(!Scope::WorkspaceSymbols.allows(Group::Files));
        assert_eq!(parsed("#x"), (Scope::Sessions, "x".into()));
        assert_eq!(parsed(": 42"), (Scope::Line, "42".into()));
        assert_eq!(parsed("?"), (Scope::Help, "".into()));
        assert_eq!(parsed("  "), (Scope::Files, "".into()));
        assert_eq!(parsed(">"), (Scope::Commands, "".into()));
    }

    #[test]
    fn the_other_modes_ignore_prefixes_or_strip_only_theirs() {
        let query = Query::parse(Mode::Commands, ">set");
        assert_eq!((query.scope, query.text.as_str()), (Scope::Commands, "set"));
        let query = Query::parse(Mode::Commands, "set");
        assert_eq!((query.scope, query.text.as_str()), (Scope::Commands, "set"));
        let query = Query::parse(Mode::Recent, ">x");
        assert_eq!((query.scope, query.text.as_str()), (Scope::Recent, ">x"));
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
        let q = q("refund");
        let files = [file("src/refunds_old/mod.rs"), file("tests/refund.rs")];
        let ranked = rank(&q, &[(Group::Files, &files)]);
        assert_eq!(ranked[0].key, files[1].key);
    }

    #[test]
    fn ties_go_to_the_shorter_then_alphabetical() {
        let query = Query::parse(Mode::Commands, "ab");
        let c = [cand("abz"), cand("ab"), cand("aby")];
        let ranked: Vec<_> = rank(&query, &[(Group::Commands, &c)])
            .into_iter()
            .map(|r| r.key)
            .collect();
        assert_eq!(
            ranked,
            [c[1].key.clone(), c[2].key.clone(), c[0].key.clone()]
        );
    }

    #[test]
    fn groups_are_capped_and_scoped() {
        let many: Vec<_> = (0..80).map(|i| file(&format!("f{i}.rs"))).collect();
        let sessions = [cand("fix")];
        let commands = [cand("find")];
        let sources: [(Group, &[Candidate]); 3] = [
            (Group::Commands, &commands),
            (Group::Files, &many),
            (Group::Sessions, &sessions),
        ];
        let ranked = rank(&q("f"), &sources);
        assert_eq!(ranked.len(), 1 + GROUP_LIMIT);
        assert!(ranked.iter().all(|r| r.group != Group::Commands));

        let ranked = rank(&q(">f"), &sources);
        assert!(ranked.iter().all(|r| r.group == Group::Commands));
        assert_eq!(rank(&q("@f"), &sources), []);
    }

    #[test]
    fn batches_of_one_group_are_ranked_together() {
        let first = [file("src/other.rs"), file("x/refund_old.rs")];
        let second = [file("tests/refund.rs")];
        let sources: [(Group, &[Candidate]); 2] = [(Group::Files, &first), (Group::Files, &second)];
        let ranked = rank(&q("refund"), &sources);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].key, second[0].key);
    }

    #[test]
    fn an_empty_query_keeps_the_source_order() {
        let c = [cand("b"), cand("a")];
        let ranked = rank(&q(">"), &[(Group::Commands, &c)]);
        assert_eq!(ranked[0].key, c[0].key);
        assert_eq!(ranked[1].key, c[1].key);
    }

    #[test]
    fn files_scope_merges_sessions_and_files_by_score() {
        let sessions = [cand_in(Group::Sessions, "orders")];
        let files = [file("src/orders.rs"), file("orders")];
        let sources: [(Group, &[Candidate]); 2] =
            [(Group::Files, &files), (Group::Sessions, &sessions)];
        let ranked = rank(&q("ord"), &sources);
        assert_eq!(ranked.len(), 3);
        // A session and a file named alike tie on score: the session first.
        assert_eq!(ranked[0].group, Group::Sessions);
        assert_eq!(ranked[1].key, files[1].key);
        assert_eq!(ranked[2].key, files[0].key);
        // A file that scores higher than a session is listed above it.
        let sessions = [cand_in(Group::Sessions, "reorder the dials")];
        let ranked = rank(
            &q("ord"),
            &[(Group::Files, &files), (Group::Sessions, &sessions)],
        );
        assert_eq!(ranked[0].group, Group::Files);
        assert_eq!(ranked[2].group, Group::Sessions);
    }

    #[test]
    fn sessions_and_files_are_each_capped_before_merging() {
        let many: Vec<_> = (0..80).map(|i| file(&format!("f{i}.rs"))).collect();
        let sessions: Vec<_> = (0..80)
            .map(|i| cand_in(Group::Sessions, &format!("f{i}")))
            .collect();
        let ranked = rank(
            &q("f"),
            &[(Group::Files, &many), (Group::Sessions, &sessions)],
        );
        assert_eq!(ranked.len(), 2 * GROUP_LIMIT);
    }

    #[test]
    fn recents_keep_their_stored_order_across_kinds_and_skip_the_missing() {
        let recents = [
            ItemKey::Command("c1".into()),
            ItemKey::Session("gone".into()),
            ItemKey::Session("s1".into()),
            ItemKey::File {
                folder: "/w".into(),
                path: "a.rs".into(),
            },
            ItemKey::Command("c2".into()),
        ];
        let order = recent_order(Scope::Files, &recents, |k| k != &recents[1]);
        let keys: Vec<_> = order.iter().map(|r| r.key.clone()).collect();
        assert_eq!(keys, [recents[2].clone(), recents[3].clone()]);
        let order = recent_order(Scope::Commands, &recents, |_| true);
        assert_eq!(order.len(), 2);
        assert!(recent_order(Scope::Help, &recents, |_| true).is_empty());
    }

    #[test]
    fn commands_list_the_recent_ones_first_then_the_table() {
        let c = |id: &str| ItemKey::Command(id.into());
        let all = [c("a"), c("b"), c("c"), c("d")];
        let recents = [
            c("c"),
            ItemKey::Session("s".into()),
            c("gone"),
            c("a"),
            c("c"),
        ];
        assert_eq!(
            command_order(&recents, &all),
            [c("c"), c("a"), c("b"), c("d")]
        );
        assert_eq!(command_order(&[], &all), all);
    }

    #[test]
    fn bindings_read_as_the_design_writes_them() {
        assert_eq!(label_for("cmd-,", false), "Ctrl ,");
        assert_eq!(label_for("ctrl-k", false), "Ctrl K");
        assert_eq!(label_for("ctrl-shift-f", false), "Ctrl Shift F");
        assert_eq!(label_for("alt-enter", false), "Alt Enter");
        assert_eq!(label_for("cmd-shift-p", false), "Ctrl Shift P");
        assert_eq!(label_for("ctrl--", false), "Ctrl -");
        assert_eq!(label_for("cmd-k cmd-s", false), "Ctrl K Ctrl S");
        assert_eq!(label_for("f4", false), "F4");
    }

    #[test]
    fn bindings_read_with_the_symbols_of_macos() {
        assert_eq!(label_for("cmd-k", true), "⌘ K");
        assert_eq!(label_for("ctrl-k", true), "⌃ K");
        assert_eq!(label_for("cmd-shift-p", true), "⇧ ⌘ P");
        assert_eq!(label_for("cmd-alt-b", true), "⌥ ⌘ B");
        assert_eq!(label_for("cmd-k cmd-s", true), "⌘ K ⌘ S");
        assert_eq!(label_for("cmd--", true), "⌘ -");
        assert_eq!(label_for("f4", true), "F4");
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
            let ranked = rank(&q(query), &[(Group::Files, &files)]);
            let took = start.elapsed();
            eprintln!("{query}: {} results in {took:?}", ranked.len());
            assert!(took.as_millis() < 200, "{query} took {took:?}");
        }
    }
}
