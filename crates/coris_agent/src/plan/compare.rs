//! What changed between a plan and the one before it (research R8).

use std::path::Path;

use coris_git::LineKind;

use super::{Part, collapsed};

/// One part of the comparison: indices into the old and the new parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The new part, unchanged.
    Same(usize),
    Changed {
        old: usize,
        new: usize,
    },
    Added(usize),
    Removed(usize),
}

/// The two plans in reading order. Every part of `new` is named once, and
/// every part of `old` that is not in it.
pub fn compare(old: &[Part], new: &[Part]) -> Vec<Mark> {
    let diff = coris_git::diff_texts(Path::new("plan"), Some(&keys(old)), Some(&keys(new)));
    let mut marks = Vec::with_capacity(new.len());
    let mut next = 0;
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for line in diff.hunks.iter().flat_map(|h| &h.lines) {
        let index = |no: Option<u32>| no.map(|n| n as usize - 1);
        match line.kind {
            LineKind::Removed => removed.extend(index(line.old_no)),
            LineKind::Added => {
                let Some(at) = index(line.new_no) else {
                    continue;
                };
                if added.is_empty() {
                    same(&mut marks, &mut next, at);
                }
                added.push(at);
                next = at + 1;
            }
            LineKind::Context => {
                let Some(at) = index(line.new_no) else {
                    continue;
                };
                run(&mut marks, &mut removed, &mut added, old, new);
                same(&mut marks, &mut next, at + 1);
            }
        }
    }
    run(&mut marks, &mut removed, &mut added, old, new);
    same(&mut marks, &mut next, new.len());
    marks
}

fn same(marks: &mut Vec<Mark>, next: &mut usize, to: usize) {
    marks.extend((*next..to).map(Mark::Same));
    *next = to.max(*next);
}

/// The k-th removed part of a run is the k-th added one, changed, when they
/// are of one kind and share enough words.
fn run(
    marks: &mut Vec<Mark>,
    removed: &mut Vec<usize>,
    added: &mut Vec<usize>,
    old: &[Part],
    new: &[Part],
) {
    for k in 0..removed.len().max(added.len()) {
        match (removed.get(k), added.get(k)) {
            (Some(&o), Some(&n)) if alike(&old[o], &new[n]) => {
                marks.push(Mark::Changed { old: o, new: n });
            }
            (o, n) => {
                marks.extend(o.map(|o| Mark::Removed(*o)));
                marks.extend(n.map(|n| Mark::Added(*n)));
            }
        }
    }
    removed.clear();
    added.clear();
}

/// One line per part: its kind and its text without the list marker, so a
/// renumbered step is no change.
fn keys(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| format!("{:?} {}\n", p.kind, collapsed(&p.source).replace('\0', " ")))
        .collect()
}

/// The same kind, and a third of the longer one's words in common.
fn alike(old: &Part, new: &Part) -> bool {
    let words = |p: &Part| -> Vec<String> {
        p.source
            .split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| !c.is_alphanumeric())
                    .to_lowercase()
            })
            .filter(|w| !w.is_empty())
            .collect()
    };
    let (a, mut b) = (words(old), words(new));
    let longer = a.len().max(b.len());
    let shared = a
        .iter()
        .filter(|w| {
            b.iter()
                .position(|x| x == *w)
                .map(|i| b.swap_remove(i))
                .is_some()
        })
        .count();
    old.kind == new.kind && shared > 0 && shared * 3 >= longer
}

/// "2 changed, 1 removed since plan 1"; `None` when nothing changed.
pub fn change_line(marks: &[Mark], previous: u32) -> Option<String> {
    let count = |f: fn(&Mark) -> bool| marks.iter().filter(|m| f(m)).count();
    let said: Vec<String> = [
        (count(|m| matches!(m, Mark::Changed { .. })), "changed"),
        (count(|m| matches!(m, Mark::Added(_))), "added"),
        (count(|m| matches!(m, Mark::Removed(_))), "removed"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    (!said.is_empty()).then(|| format!("{} since plan {previous}", said.join(", ")))
}
