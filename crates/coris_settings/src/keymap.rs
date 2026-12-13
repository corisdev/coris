//! The user's keymap (`017-settings-keymap`): `~/.config/coris/keymap.json`
//! holds only the bindings that differ from the base keymap, one entry per
//! action. This module reads and writes the file and resolves it against the
//! defaults into the rows of the Keymap page, with conflicts, filters and
//! search. Keys are GPUI keystroke text: modifiers joined by `-`, chord steps
//! separated by a space.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SettingsError;
use crate::write::write_atomic;

/// One entry of `keymap.json`: a User binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeymapEntry {
    pub keys: String,
    /// A GPUI action name, `namespace::Name`.
    pub action: String,
    /// A key context; `None` is everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
}

/// An entry of the file that was not applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// 1-based position in the file's list; 0 for the whole file.
    pub index: usize,
    pub reason: String,
}

/// The entries of `path`, and the ones that could not be read. A missing or
/// empty file has no entries.
pub fn read_keymap(path: &Path) -> (Vec<KeymapEntry>, Vec<Skipped>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (Vec::new(), Vec::new());
    };
    let whole = |reason: String| (Vec::new(), vec![Skipped { index: 0, reason }]);
    let value =
        match jsonc_parser::parse_to_serde_value(&text, &jsonc_parser::ParseOptions::default()) {
            Ok(value) => value,
            Err(e) => return whole(format!("line {}: {}", e.line_display(), e.kind())),
        };
    let items = match value {
        Value::Null => return (Vec::new(), Vec::new()),
        Value::Array(items) => items,
        _ => return whole("not a list".into()),
    };
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let index = i + 1;
        let Value::Object(object) = item else {
            skipped.push(Skipped {
                index,
                reason: "not an object".into(),
            });
            continue;
        };
        let text = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_owned);
        let (Some(keys), Some(action)) = (text("keys"), text("action")) else {
            let reason = if text("keys").is_none() {
                "no keys"
            } else {
                "no action"
            };
            skipped.push(Skipped {
                index,
                reason: reason.into(),
            });
            continue;
        };
        entries.push(KeymapEntry {
            keys,
            action,
            when: text("when"),
        });
    }
    (entries, skipped)
}

/// Writes `entries` as the whole of `path`.
pub fn write_keymap(path: &Path, entries: &[KeymapEntry]) -> Result<(), SettingsError> {
    let mut text = serde_json::to_string_pretty(entries).map_err(|e| SettingsError::Invalid {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    text.push('\n');
    write_atomic(path, &text)
}

/// An action as the base keymap binds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultBinding {
    pub action: String,
    /// `None`: the base does not bind it.
    pub keys: Option<String>,
    pub when: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Default,
    User,
    NotSet,
}

/// One row of the Keymap page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub action: String,
    pub keys: Option<String>,
    pub when: Option<String>,
    pub default_keys: Option<String>,
    pub default_when: Option<String>,
    pub source: Source,
    /// Another row's action on the same keys in an overlapping context.
    pub conflict: Option<String>,
}

/// The root key context: active wherever focus is.
const ROOT_CONTEXT: &str = "Shell";

/// Whether bindings in contexts `a` and `b` can both be active.
fn overlaps(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (None | Some(ROOT_CONTEXT), _) | (_, None | Some(ROOT_CONTEXT)) => true,
        (Some(a), Some(b)) => a == b,
    }
}

/// The rows for `defaults`, in their order, with the user's entries applied:
/// an action's last entry replaces its default.
pub fn resolve(defaults: &[DefaultBinding], user: &[KeymapEntry]) -> Vec<Row> {
    let mut rows: Vec<Row> = defaults
        .iter()
        .map(|d| {
            let mine = user.iter().rev().find(|e| e.action == d.action);
            let (keys, when) = match mine {
                Some(e) => (Some(e.keys.clone()), e.when.clone()),
                None => (d.keys.clone(), d.when.clone()),
            };
            let changed = mine.is_some() && (keys != d.keys || when != d.when);
            let source = match (&keys, changed) {
                (_, true) => Source::User,
                (Some(_), false) => Source::Default,
                (None, false) => Source::NotSet,
            };
            Row {
                action: d.action.clone(),
                keys,
                when,
                default_keys: d.keys.clone(),
                default_when: d.when.clone(),
                source,
                conflict: None,
            }
        })
        .collect();
    for i in 0..rows.len() {
        let conflict = rows.iter().enumerate().find_map(|(j, other)| {
            let row = &rows[i];
            (j != i
                && row.keys.is_some()
                && row.keys == other.keys
                && overlaps(row.when.as_deref(), other.when.as_deref()))
            .then(|| other.action.clone())
        });
        rows[i].conflict = conflict;
    }
    rows
}

/// Which rows the page shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Changed,
    Conflicts,
}

/// What the search field holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Query {
    /// Part of an action's label, case ignored.
    Text(String),
    /// A pressed combination: rows bound to it, or to a chord starting
    /// with it.
    Keys(String),
}

/// The changed and the conflicting rows, over the whole keymap.
pub fn counts(rows: &[Row]) -> (usize, usize) {
    let changed = rows.iter().filter(|r| r.source == Source::User).count();
    let conflicts = rows.iter().filter(|r| r.conflict.is_some()).count();
    (changed, conflicts)
}

/// The indexes of the rows that pass `filter` and `query`; `labels[i]` is
/// row `i`'s action label.
pub fn filter_rows(rows: &[Row], labels: &[&str], filter: Filter, query: &Query) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| match filter {
            Filter::All => true,
            Filter::Changed => r.source == Source::User,
            Filter::Conflicts => r.conflict.is_some(),
        })
        .filter(|(i, r)| match query {
            Query::Text(text) => labels
                .get(*i)
                .is_some_and(|l| l.to_lowercase().contains(&text.to_lowercase())),
            Query::Keys(keys) => r
                .keys
                .as_deref()
                .is_some_and(|k| k == keys || k.starts_with(&format!("{keys} "))),
        })
        .map(|(i, _)| i)
        .collect()
}

/// The file's entries after binding `action` to `keys` in `when`: its
/// earlier entries go, and a new one is added last, unless the binding is
/// the default (`default`, the default keys and context).
pub fn set_binding(
    user: &[KeymapEntry],
    action: &str,
    keys: &str,
    when: Option<&str>,
    default: (Option<&str>, Option<&str>),
) -> Vec<KeymapEntry> {
    let mut out = reset(user, action);
    if default != (Some(keys), when) {
        out.push(KeymapEntry {
            keys: keys.to_owned(),
            action: action.to_owned(),
            when: when.map(str::to_owned),
        });
    }
    out
}

/// The file's entries without `action`'s.
pub fn reset(user: &[KeymapEntry], action: &str) -> Vec<KeymapEntry> {
    user.iter()
        .filter(|e| e.action != action)
        .cloned()
        .collect()
}

/// The key caps of `keys`, one list per chord step, with macOS symbols when
/// `mac` and Linux names otherwise.
pub fn key_caps(keys: &str, mac: bool) -> Vec<Vec<String>> {
    keys.split_whitespace()
        .map(|step| {
            let parts: Vec<&str> = step.split('-').collect();
            // A trailing `-` is the minus key: `ctrl--`.
            let (mods, key) = match parts.as_slice() {
                [.., "", ""] => (&parts[..parts.len() - 2], "-"),
                [mods @ .., key] => (mods, *key),
                [] => (&parts[..0], ""),
            };
            mods.iter()
                .map(|m| modifier(m, mac).to_owned())
                .chain(std::iter::once(key_name(key)))
                .collect()
        })
        .collect()
}

fn modifier(m: &str, mac: bool) -> &str {
    match (m, mac) {
        ("cmd", true) => "⌘",
        ("ctrl", true) => "⌃",
        ("alt", true) => "⌥",
        ("shift", true) => "⇧",
        ("cmd" | "ctrl", false) => "Ctrl",
        ("alt", false) => "Alt",
        ("shift", false) => "Shift",
        ("fn", _) => "Fn",
        ("platform" | "super" | "win", _) => "Super",
        (other, _) => other,
    }
}

fn key_name(key: &str) -> String {
    match key {
        "pageup" => "Page Up".into(),
        "pagedown" => "Page Down".into(),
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

    fn entry(keys: &str, action: &str, when: Option<&str>) -> KeymapEntry {
        KeymapEntry {
            keys: keys.into(),
            action: action.into(),
            when: when.map(Into::into),
        }
    }

    fn default(action: &str, keys: Option<&str>, when: Option<&str>) -> DefaultBinding {
        DefaultBinding {
            action: action.into(),
            keys: keys.map(Into::into),
            when: when.map(Into::into),
        }
    }

    fn read(text: &str) -> (Vec<KeymapEntry>, Vec<Skipped>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.json");
        std::fs::write(&path, text).unwrap();
        read_keymap(&path)
    }

    #[test]
    fn a_missing_file_has_no_entries() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            read_keymap(&dir.path().join("keymap.json")),
            (Vec::new(), Vec::new())
        );
    }

    #[test]
    fn comments_and_trailing_commas_are_read() {
        let (entries, skipped) = read(
            r#"[
                // mine
                { "keys": "ctrl-b", "action": "a::B", "when": "Terminal" },
            ]"#,
        );
        assert_eq!(entries, [entry("ctrl-b", "a::B", Some("Terminal"))]);
        assert!(skipped.is_empty());
    }

    #[test]
    fn a_file_that_is_not_a_list_is_skipped_whole() {
        let (entries, skipped) = read(r#"{ "keys": "ctrl-b" }"#);
        assert!(entries.is_empty());
        assert_eq!(
            skipped,
            [Skipped {
                index: 0,
                reason: "not a list".into()
            }]
        );
        let (_, skipped) = read("[ { ");
        assert_eq!(skipped[0].index, 0);
        assert!(skipped[0].reason.starts_with("line 1"));
    }

    #[test]
    fn bad_entries_are_skipped_and_the_rest_read() {
        let (entries, skipped) = read(
            r#"[ 3,
                { "action": "a::A" },
                { "keys": "ctrl-x" },
                { "keys": "ctrl-y", "action": "a::Y" } ]"#,
        );
        assert_eq!(entries, [entry("ctrl-y", "a::Y", None)]);
        let reasons: Vec<_> = skipped
            .iter()
            .map(|s| (s.index, s.reason.as_str()))
            .collect();
        assert_eq!(
            reasons,
            [(1, "not an object"), (2, "no keys"), (3, "no action")]
        );
    }

    #[test]
    fn written_entries_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deeper").join("keymap.json");
        let entries = vec![
            entry("ctrl-k s", "editor::Save", Some("Shell")),
            entry("ctrl-b", "a::B", None),
        ];
        write_keymap(&path, &entries).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("null"), "no when is left out: {text}");
        assert_eq!(read_keymap(&path), (entries, Vec::new()));
    }

    #[test]
    fn rows_have_their_source() {
        let defaults = [
            default("a::K", Some("ctrl-k"), None),
            default("a::P", Some("ctrl-p"), None),
            default("a::N", None, None),
            default("a::S", Some("ctrl-s"), Some("Shell")),
        ];
        let user = [
            entry("ctrl-1", "a::P", None),
            entry("ctrl-2", "a::P", None),
            entry("ctrl-s", "a::S", Some("Shell")),
            entry("ctrl-9", "z::Unknown", None),
        ];
        let rows = resolve(&defaults, &user);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].source, Source::Default);
        assert_eq!(
            (rows[1].keys.as_deref(), rows[1].source),
            (Some("ctrl-2"), Source::User)
        );
        assert_eq!(rows[1].default_keys.as_deref(), Some("ctrl-p"));
        assert_eq!(rows[2].source, Source::NotSet);
        assert_eq!(rows[3].source, Source::Default, "equal to the default");
    }

    #[test]
    fn conflicts_need_equal_keys_in_overlapping_contexts() {
        let defaults = [
            default("a::One", Some("ctrl-b"), None),
            default("a::Two", Some("ctrl-b"), None),
            default("a::Root", Some("ctrl-y"), Some("Shell")),
            default("a::Term", Some("ctrl-y"), Some("Terminal")),
            default("a::Git", Some("ctrl-g"), Some("GitPanel")),
            default("a::Term2", Some("ctrl-g"), Some("Terminal")),
        ];
        let rows = resolve(&defaults, &[]);
        let conflicts: Vec<_> = rows.iter().map(|r| r.conflict.as_deref()).collect();
        assert_eq!(
            conflicts,
            [
                Some("a::Two"),
                Some("a::One"),
                Some("a::Term"),
                Some("a::Root"),
                None,
                None
            ]
        );
    }

    fn sample_rows() -> Vec<Row> {
        let defaults = [
            default("a::Palette", Some("ctrl-k"), None),
            default("a::Stage", Some("ctrl-k s"), Some("GitPanel")),
            default("a::Split", Some("ctrl-\\"), None),
            default("a::Sidebar", Some("ctrl-b"), None),
            default("a::New", None, None),
        ];
        resolve(&defaults, &[entry("ctrl-b", "a::Split", None)])
    }

    const LABELS: [&str; 5] = [
        "Open command palette",
        "Stage file",
        "Split right",
        "Toggle sessions sidebar",
        "New session",
    ];

    #[test]
    fn search_by_name_ignores_case() {
        let rows = sample_rows();
        let found = filter_rows(&rows, &LABELS, Filter::All, &Query::Text("SPLIT".into()));
        assert_eq!(found, [2]);
        let all = filter_rows(&rows, &LABELS, Filter::All, &Query::Text(String::new()));
        assert_eq!(all.len(), 5);
    }

    #[test]
    fn search_by_keys_finds_chords_that_start_with_them() {
        let rows = sample_rows();
        let found = filter_rows(&rows, &LABELS, Filter::All, &Query::Keys("ctrl-k".into()));
        assert_eq!(found, [0, 1]);
        let found = filter_rows(&rows, &LABELS, Filter::All, &Query::Keys("ctrl-s".into()));
        assert!(found.is_empty());
    }

    #[test]
    fn filters_keep_their_rows_and_counts_cover_everything() {
        let rows = sample_rows();
        let any = Query::Text(String::new());
        assert_eq!(filter_rows(&rows, &LABELS, Filter::Changed, &any), [2]);
        assert_eq!(filter_rows(&rows, &LABELS, Filter::Conflicts, &any), [2, 3]);
        assert_eq!(counts(&rows), (1, 2));
        let none = filter_rows(&rows, &LABELS, Filter::All, &Query::Text("zzz".into()));
        assert!(none.is_empty());
        assert_eq!(counts(&rows), (1, 2));
    }

    #[test]
    fn set_binding_replaces_and_appends_or_removes_at_the_default() {
        let user = vec![
            entry("ctrl-1", "a::A", None),
            entry("ctrl-2", "a::B", None),
            entry("ctrl-3", "a::A", None),
        ];
        let out = set_binding(&user, "a::A", "ctrl-9", None, (Some("ctrl-a"), None));
        assert_eq!(
            out,
            [entry("ctrl-2", "a::B", None), entry("ctrl-9", "a::A", None)]
        );
        let back = set_binding(&out, "a::A", "ctrl-a", None, (Some("ctrl-a"), None));
        assert_eq!(back, [entry("ctrl-2", "a::B", None)]);
        let added = set_binding(&back, "a::N", "ctrl-n", None, (None, None));
        assert_eq!(added.last(), Some(&entry("ctrl-n", "a::N", None)));
    }

    #[test]
    fn reset_removes_the_action_and_keeps_the_order() {
        let user = vec![
            entry("ctrl-1", "a::A", None),
            entry("ctrl-2", "a::B", None),
            entry("ctrl-3", "a::C", None),
        ];
        assert_eq!(
            reset(&user, "a::B"),
            [entry("ctrl-1", "a::A", None), entry("ctrl-3", "a::C", None)]
        );
    }

    #[test]
    fn key_caps_per_platform() {
        let caps = |k, mac| key_caps(k, mac);
        assert_eq!(caps("ctrl-shift-p", false), [["Ctrl", "Shift", "P"]]);
        assert_eq!(caps("cmd-shift-p", false), [["Ctrl", "Shift", "P"]]);
        assert_eq!(caps("cmd-alt-b", true), [["⌘", "⌥", "B"]]);
        assert_eq!(caps("ctrl-k s", false), [vec!["Ctrl", "K"], vec!["S"]]);
        assert_eq!(caps("ctrl-enter", true), [["⌃", "Enter"]]);
        assert_eq!(caps("ctrl-`", false), [["Ctrl", "`"]]);
        assert_eq!(caps("shift-pageup", false), [["Shift", "Page Up"]]);
        assert_eq!(caps("ctrl--", false), [["Ctrl", "-"]]);
        assert_eq!(caps("f4", false), [["F4"]]);
    }
}
