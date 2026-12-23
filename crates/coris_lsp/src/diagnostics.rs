//! Diagnostics in Coris's types, the store per file and server, shifting
//! through edits, and the PROBLEMS rows (research R2, R9; data-model.md
//! `Diagnostic`, "Problem row").

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::ServerKey;
use crate::change::Raw;
use crate::document::Edit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// UTF-8 bytes of the document (or of the file on disk when not open).
    pub range: Range<usize>,
    /// 1-based line and column (characters) of the start, for lists.
    pub line: u32,
    pub column: u32,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
    pub code: Option<String>,
    pub server: ServerKey,
    /// As the server sent it: asking for its fixes needs it back.
    pub raw: Raw,
}

/// Moves `ranges` through `edits` (each against the text before it): text
/// inserted before a range shifts it, an edit inside it grows or shrinks
/// it. A range whose text was deleted entirely becomes `None` (US2 s4).
pub fn shift_ranges(ranges: &mut [Option<Range<usize>>], edits: &[Edit]) {
    for edit in edits {
        let (start, end) = (edit.range.start, edit.range.end.max(edit.range.start));
        let inserted = edit.text.len();
        let delta = inserted as isize - (end - start) as isize;
        let moved = |x: usize| (x as isize + delta).max(0) as usize;
        for slot in ranges.iter_mut() {
            let Some(r) = slot.as_mut() else { continue };
            if end <= r.start {
                // Entirely before the range, or typed at its very start:
                // the new text is not the text it was about.
                r.start = moved(r.start);
                r.end = moved(r.end);
            } else if start >= r.end && !(start == r.end && r.start == r.end) {
                // Entirely after: nothing moves.
            } else if start <= r.start && end >= r.end && r.start < r.end && start < end {
                // The range's text is gone.
                *slot = None;
            } else {
                // Overlapping: keep what is left, covering the new text.
                r.start = r.start.min(start);
                r.end = if end >= r.end {
                    start + inserted
                } else {
                    moved(r.end)
                };
            }
        }
    }
}

/// Diagnostics of every file, per server, with a generation per file so a
/// view redraws only the files that changed.
#[derive(Debug, Default)]
pub struct Store {
    by_path: BTreeMap<PathBuf, BTreeMap<ServerKey, Vec<Diagnostic>>>,
    generation: BTreeMap<PathBuf, u64>,
    next: u64,
}

impl Store {
    pub fn set(&mut self, path: &Path, server: &ServerKey, items: Vec<Diagnostic>) {
        let per = self.by_path.entry(path.to_path_buf()).or_default();
        if items.is_empty() {
            per.remove(server);
        } else {
            per.insert(server.clone(), items);
        }
        if per.is_empty() {
            self.by_path.remove(path);
        }
        self.bump(path);
    }

    /// Drops every diagnostic of `server` (it stopped or crashed).
    pub fn clear_server(&mut self, server: &ServerKey) {
        let paths: Vec<PathBuf> = self
            .by_path
            .iter()
            .filter(|(_, per)| per.contains_key(server))
            .map(|(p, _)| p.clone())
            .collect();
        for path in paths {
            self.set(&path, server, Vec::new());
        }
    }

    /// Shifts `path`'s diagnostics through edits made to its open document.
    pub fn edit(&mut self, path: &Path, edits: &[Edit], text: &str) {
        let Some(per) = self.by_path.get_mut(path) else {
            return;
        };
        for items in per.values_mut() {
            let mut ranges: Vec<_> = items.iter().map(|d| Some(d.range.clone())).collect();
            shift_ranges(&mut ranges, edits);
            let mut kept = Vec::with_capacity(items.len());
            for (mut d, r) in items.drain(..).zip(ranges) {
                if let Some(r) = r {
                    let (line, column) = line_column(text, r.start);
                    d.range = r;
                    d.line = line;
                    d.column = column;
                    kept.push(d);
                }
            }
            *items = kept;
        }
        self.bump(path);
    }

    fn bump(&mut self, path: &Path) {
        self.next += 1;
        self.generation.insert(path.to_path_buf(), self.next);
    }

    /// Changes each time `path`'s diagnostics change.
    pub fn generation(&self, path: &Path) -> u64 {
        self.generation.get(path).copied().unwrap_or(0)
    }

    /// Every server's diagnostics for `path`, most severe first, then by
    /// position.
    pub fn for_path(&self, path: &Path) -> Vec<Diagnostic> {
        let mut all: Vec<Diagnostic> = self
            .by_path
            .get(path)
            .map(|per| per.values().flatten().cloned().collect())
            .unwrap_or_default();
        all.sort_by(|a, b| {
            (a.range.start, a.severity, &a.message).cmp(&(b.range.start, b.severity, &b.message))
        });
        all
    }

    /// The PROBLEMS rows of `folder`: errors first, then path, then
    /// position.
    pub fn rows(&self, folder: &Path) -> Vec<(PathBuf, Diagnostic)> {
        let mut rows: Vec<(PathBuf, Diagnostic)> = self
            .by_path
            .iter()
            .filter(|(p, _)| p.starts_with(folder))
            .flat_map(|(p, per)| per.values().flatten().map(|d| (p.clone(), d.clone())))
            .collect();
        rows.sort_by(|(pa, a), (pb, b)| {
            (a.severity, pa, a.range.start).cmp(&(b.severity, pb, b.range.start))
        });
        rows
    }

    /// Errors and warnings in `folder`.
    pub fn counts(&self, folder: &Path) -> (usize, usize) {
        let mut counts = (0, 0);
        for (_, per) in self.by_path.iter().filter(|(p, _)| p.starts_with(folder)) {
            for d in per.values().flatten() {
                match d.severity {
                    Severity::Error => counts.0 += 1,
                    Severity::Warning => counts.1 += 1,
                    _ => {}
                }
            }
        }
        counts
    }
}

fn line_column(text: &str, offset: usize) -> (u32, u32) {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32 + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, before[start..].chars().count() as u32 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(range: Range<usize>, text: &str) -> Edit {
        Edit {
            range,
            text: text.into(),
        }
    }

    fn shifted(range: Range<usize>, edits: &[Edit]) -> Option<Range<usize>> {
        let mut ranges = [Some(range)];
        shift_ranges(&mut ranges, edits);
        ranges[0].clone()
    }

    #[test]
    fn insertions_before_move_the_range() {
        assert_eq!(shifted(10..14, &[edit(2..2, "abc")]), Some(13..17));
        assert_eq!(shifted(10..14, &[edit(2..5, "")]), Some(7..11));
    }

    #[test]
    fn edits_after_change_nothing() {
        assert_eq!(shifted(10..14, &[edit(20..22, "x")]), Some(10..14));
        assert_eq!(shifted(10..14, &[edit(14..14, "x")]), Some(10..14));
    }

    #[test]
    fn edits_inside_grow_or_shrink_the_range() {
        assert_eq!(shifted(10..14, &[edit(12..12, "xx")]), Some(10..16));
        assert_eq!(shifted(10..14, &[edit(11..13, "")]), Some(10..12));
        // Typing at the very start of the range moves it.
        assert_eq!(shifted(10..14, &[edit(10..10, "x")]), Some(11..15));
    }

    #[test]
    fn deleting_the_text_drops_the_range() {
        assert_eq!(shifted(10..14, &[edit(8..16, "")]), None);
        assert_eq!(shifted(10..14, &[edit(10..14, "")]), None);
    }

    #[test]
    fn overlapping_edits_keep_what_is_left() {
        assert_eq!(shifted(10..14, &[edit(8..12, "y")]), Some(8..11));
        assert_eq!(shifted(10..14, &[edit(12..20, "z")]), Some(10..13));
    }

    fn diag(server: &str, severity: Severity, start: usize) -> Diagnostic {
        Diagnostic {
            range: start..start + 1,
            line: 1,
            column: start as u32 + 1,
            severity,
            message: format!("m{start}"),
            source: None,
            code: None,
            server: ServerKey {
                project_root: "/api".into(),
                server: server.into(),
            },
            raw: Raw(serde_json::Value::Null),
        }
    }

    #[test]
    fn the_store_merges_servers_sorts_rows_and_counts() {
        let mut store = Store::default();
        let ra = diag("ra", Severity::Warning, 5).server;
        let taplo = diag("taplo", Severity::Error, 0).server;
        store.set(
            Path::new("/api/b.rs"),
            &ra,
            vec![diag("ra", Severity::Warning, 5)],
        );
        store.set(
            Path::new("/api/a.rs"),
            &ra,
            vec![
                diag("ra", Severity::Warning, 3),
                diag("ra", Severity::Error, 9),
            ],
        );
        store.set(
            Path::new("/api/a.rs"),
            &taplo,
            vec![diag("taplo", Severity::Error, 0)],
        );
        store.set(
            Path::new("/web/c.rs"),
            &ra,
            vec![diag("ra", Severity::Error, 0)],
        );
        assert_eq!(store.counts(Path::new("/api")), (2, 2));
        let rows: Vec<_> = store
            .rows(Path::new("/api"))
            .iter()
            .map(|(p, d)| {
                (
                    p.file_name().unwrap().to_str().unwrap().to_owned(),
                    d.range.start,
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("a.rs".into(), 0),
                ("a.rs".into(), 9),
                ("a.rs".into(), 3),
                ("b.rs".into(), 5)
            ]
        );
        assert_eq!(store.for_path(Path::new("/api/a.rs")).len(), 3);
        let before = store.generation(Path::new("/api/a.rs"));
        store.clear_server(&taplo);
        assert!(store.generation(Path::new("/api/a.rs")) > before);
        assert_eq!(store.counts(Path::new("/api")), (1, 2));
        assert_eq!(store.generation(Path::new("/nothing")), 0);
    }

    #[test]
    fn editing_shifts_and_updates_line_and_column() {
        let mut store = Store::default();
        let ra = diag("ra", Severity::Error, 0).server;
        let mut d = diag("ra", Severity::Error, 4);
        d.range = 4..6;
        store.set(Path::new("/api/a.rs"), &ra, vec![d]);
        store.edit(Path::new("/api/a.rs"), &[edit(0..0, "x\n")], "x\nabc de\n");
        let d = &store.for_path(Path::new("/api/a.rs"))[0];
        assert_eq!(d.range, 6..8);
        assert_eq!((d.line, d.column), (2, 5));
        store.edit(Path::new("/api/a.rs"), &[edit(5..9, "")], "x\nabc\n");
        assert!(store.for_path(Path::new("/api/a.rs")).is_empty());
    }
}
