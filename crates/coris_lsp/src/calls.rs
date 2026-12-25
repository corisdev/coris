//! Who calls a function, and what it calls (`078` US3): the calls a server
//! answers with, and the tree the References tab shows. The tree asks
//! nobody: it says which function to ask about, and takes the answers.

use std::path::Path;

use crate::ServerKey;
use crate::change::Raw;
use crate::registry::Location;

/// The calls kept of one answer.
pub const LIMIT: usize = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Callers,
    Called,
}

/// A function of a tree of calls.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub name: String,
    /// Where its name stands.
    pub at: Location,
    /// Where it calls, or for [`Direction::Called`] is called, all in the
    /// caller's file. Empty only for the function asked about.
    pub places: Vec<Location>,
    /// The server that knows it, which is asked for its calls.
    pub server: ServerKey,
    pub(crate) raw: Raw,
}

impl Call {
    /// Where a click on it leads: the first call, else its name.
    pub fn place(&self) -> &Location {
        self.places.first().unwrap_or(&self.at)
    }

    fn is(&self, other: &Self) -> bool {
        (&self.at.path, &self.name, &self.at.range)
            == (&other.at.path, &other.name, &other.at.range)
    }
}

/// One answer: at most [`LIMIT`] calls, and whether there were more.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Calls {
    pub calls: Vec<Call>,
    pub more: bool,
}

/// What is known of a function's calls.
#[derive(Debug)]
enum Level {
    Closed,
    Asking,
    Failed(String),
    Open(Found),
    Folded(Found),
}

/// The nodes of an answer.
#[derive(Debug, Default)]
struct Found {
    nodes: Vec<usize>,
    more: bool,
}

#[derive(Debug)]
struct Node {
    call: Call,
    parent: Option<usize>,
    /// It is above itself in the tree.
    again: bool,
    level: Level,
}

/// Names a row for as long as the tree lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowId {
    node: usize,
    /// The row below the node's that tells what became of its question.
    note: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    Call,
    /// A function that is above itself: it opens no further.
    Again,
    /// Below the calls of a level that had more than [`LIMIT`].
    More,
    Asking,
    Failed(String),
    /// The answer was empty.
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: RowId,
    pub depth: usize,
    pub kind: RowKind,
}

/// The function asked about and the levels opened so far.
#[derive(Debug)]
pub struct CallTree {
    /// The first is the function asked about.
    nodes: Vec<Node>,
    direction: Direction,
    /// These stay when other rows open.
    selected: Option<RowId>,
    opened: Option<RowId>,
}

impl CallTree {
    /// Its first level waits for the answer about `root`.
    pub fn new(root: Call, direction: Direction) -> Self {
        Self {
            nodes: vec![Node {
                call: root,
                parent: None,
                again: false,
                level: Level::Asking,
            }],
            direction,
            selected: None,
            opened: None,
        }
    }

    /// The function asked about, which has no row of its own.
    pub const ROOT: RowId = RowId {
        node: 0,
        note: false,
    };

    pub fn root(&self) -> &Call {
        &self.nodes[0].call
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// Opens or folds a row; a failed one asks again, also from the row that
    /// says so. Returns the function to ask about when that is needed.
    pub fn toggle(&mut self, row: RowId) -> Option<&Call> {
        let node = &mut self.nodes[row.node];
        if node.again || row.note && !matches!(node.level, Level::Failed(_)) {
            return None;
        }
        let (level, ask) = match std::mem::replace(&mut node.level, Level::Closed) {
            Level::Closed | Level::Failed(_) => (Level::Asking, true),
            Level::Open(found) => (Level::Folded(found), false),
            Level::Folded(found) => (Level::Open(found), false),
            Level::Asking => (Level::Asking, false),
        };
        node.level = level;
        if matches!(node.level, Level::Folded(_)) {
            // What is hidden now cannot stay selected.
            let hidden = |id: RowId| {
                id.node == row.node && id.note || self.above(id.node).any(|n| n == row.node)
            };
            if self.selected.is_some_and(hidden) {
                self.selected = Some(row);
            }
        }
        ask.then(|| &self.nodes[row.node].call)
    }

    /// Folds every row.
    pub fn collapse_all(&mut self) {
        for node in 1..self.nodes.len() {
            let level = &mut self.nodes[node].level;
            if let Level::Open(found) = level {
                *level = Level::Folded(std::mem::take(found));
            }
        }
        if let Some(id) = self.selected {
            let line = std::iter::once(id.node).chain(self.above(id.node));
            let top = line.filter(|n| *n != 0).last();
            let hidden = !self.rows().iter().any(|r| r.id == id);
            if let Some(node) = top.filter(|_| hidden) {
                self.selected = Some(RowId { node, note: false });
            }
        }
    }

    /// The nodes above `node`, the nearest first.
    fn above(&self, node: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(self.nodes[node].parent, |n| self.nodes[*n].parent)
    }

    /// The answer about `row`; dropped unless it waits for one.
    pub fn answer(&mut self, row: RowId, answer: Result<Calls, String>) {
        if !matches!(self.nodes[row.node].level, Level::Asking) {
            return;
        }
        let level = match answer {
            Err(e) => Level::Failed(e),
            Ok(Calls { calls, more }) => {
                let line: Vec<usize> = std::iter::once(row.node)
                    .chain(self.above(row.node))
                    .collect();
                let mut nodes = Vec::with_capacity(calls.len());
                for call in calls {
                    let again = line.iter().any(|n| self.nodes[*n].call.is(&call));
                    nodes.push(self.nodes.len());
                    self.nodes.push(Node {
                        call,
                        parent: Some(row.node),
                        again,
                        level: Level::Closed,
                    });
                }
                Level::Open(Found { nodes, more })
            }
        };
        self.nodes[row.node].level = level;
    }

    /// The rows on screen.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        self.push_rows(0, 0, &mut rows);
        rows
    }

    fn push_rows(&self, node: usize, depth: usize, rows: &mut Vec<Row>) {
        let id = RowId { node, note: true };
        let mut note = |kind| rows.push(Row { id, depth, kind });
        match &self.nodes[node].level {
            Level::Closed | Level::Folded(_) => {}
            Level::Asking => note(RowKind::Asking),
            Level::Failed(e) => note(RowKind::Failed(e.clone())),
            Level::Open(found) if found.nodes.is_empty() => note(RowKind::None),
            Level::Open(found) => {
                for node in &found.nodes {
                    rows.push(Row {
                        id: RowId {
                            node: *node,
                            note: false,
                        },
                        depth,
                        kind: match self.nodes[*node].again {
                            true => RowKind::Again,
                            false => RowKind::Call,
                        },
                    });
                    self.push_rows(*node, depth + 1, rows);
                }
                if found.more {
                    let kind = RowKind::More;
                    rows.push(Row { id, depth, kind });
                }
            }
        }
    }

    /// The function of a row; `None` for the rows that only tell something.
    pub fn call(&self, row: RowId) -> Option<&Call> {
        (!row.note).then(|| &self.nodes[row.node].call)
    }

    /// Whether the row's own calls show; `None` when it cannot open.
    pub fn is_open(&self, row: RowId) -> Option<bool> {
        let node = &self.nodes[row.node];
        (!row.note && !node.again)
            .then_some(!matches!(node.level, Level::Closed | Level::Folded(_)))
    }

    pub fn selected(&self) -> Option<RowId> {
        self.selected
    }

    pub fn select(&mut self, row: RowId) {
        self.selected = Some(row);
    }

    /// Selects the row `down` or up from the selected one; the first row
    /// when there is none.
    pub fn select_beside(&mut self, down: bool) {
        let rows = self.rows();
        let at = rows.iter().position(|r| Some(r.id) == self.selected);
        let to = match at {
            None => 0,
            Some(at) if down => (at + 1).min(rows.len() - 1),
            Some(at) => at.saturating_sub(1),
        };
        if let Some(row) = rows.get(to) {
            self.selected = Some(row.id);
        }
    }

    /// The row above that `row` is under.
    pub fn parent(&self, row: RowId) -> Option<RowId> {
        let node = match row.note {
            true => row.node,
            false => self.nodes[row.node].parent?,
        };
        (node != 0).then_some(RowId { node, note: false })
    }

    /// The call after (or before) the selected row among those shown,
    /// wrapping; none opens for it. A selected call that is not open in the
    /// editor yet is itself the next one.
    pub fn step(&mut self, forward: bool) -> Option<RowId> {
        let rows = self.rows();
        let calls: Vec<usize> = (0..rows.len()).filter(|n| !rows[*n].id.note).collect();
        let count = calls.len();
        if count == 0 {
            return None;
        }
        let at = rows.iter().position(|r| Some(r.id) == self.selected);
        // The first call at or after the selection, and whether going
        // forward leaves it.
        let next = calls.iter().position(|n| Some(*n) >= at).unwrap_or(0);
        let leave = at.is_some_and(|at| calls[next] == at) && self.opened == self.selected;
        let to = match (forward, leave) {
            (true, true) => (next + 1) % count,
            (true, false) => next,
            (false, _) => (next + count - 1) % count,
        };
        Some(rows[calls[to]].id)
    }

    /// Selects a call and takes it as the one the editor shows.
    pub fn open(&mut self, row: RowId) -> Option<&Location> {
        if row.note {
            return None;
        }
        self.selected = Some(row);
        self.opened = Some(row);
        Some(self.nodes[row.node].call.place())
    }

    /// The call the editor shows, its number among those on screen, from 1,
    /// and how many these are.
    pub fn opened(&self) -> Option<(&Call, usize, usize)> {
        let rows = self.rows();
        let calls: Vec<RowId> = rows.iter().map(|r| r.id).filter(|id| !id.note).collect();
        let at = calls.iter().position(|id| Some(*id) == self.opened)?;
        Some((self.call(calls[at])?, at + 1, calls.len()))
    }

    /// The calls of the first level, folded or not, and whether there were
    /// more. `None` until the answer came.
    pub fn direct(&self) -> Option<(Vec<&Call>, bool)> {
        let Level::Open(found) = &self.nodes[0].level else {
            return None;
        };
        let calls = found.nodes.iter().map(|n| &self.nodes[*n].call).collect();
        Some((calls, found.more))
    }

    /// Functions on the first level, and how many of them are in files that
    /// `changed` does not name. `None` until the answer came.
    pub fn summary(&self, changed: impl Fn(&Path) -> bool) -> Option<(usize, usize)> {
        let Level::Open(found) = &self.nodes[0].level else {
            return None;
        };
        let same = |n: &&usize| !changed(&self.nodes[**n].call.at.path);
        Some((found.nodes.len(), found.nodes.iter().filter(same).count()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str) -> Call {
        let place = |line: u32| Location {
            path: format!("/api/{name}.rs").into(),
            range: line as usize * 10..line as usize * 10 + 4,
            line,
            column: 1,
            text: String::new(),
            read_only: false,
        };
        Call {
            name: name.into(),
            at: place(1),
            places: vec![place(5), place(7)],
            server: ServerKey {
                project_root: "/api".into(),
                server: "fake".into(),
            },
            raw: Raw::default(),
        }
    }

    fn calls(names: &[&str]) -> Result<Calls, String> {
        Ok(Calls {
            calls: names.iter().map(|n| call(n)).collect(),
            more: false,
        })
    }

    /// The rows, two spaces for each level.
    fn shown(tree: &CallTree) -> Vec<String> {
        let text = |row: &Row| {
            let name = tree.call(row.id).map_or("", |c| &c.name);
            let kind = match &row.kind {
                RowKind::Call => "",
                RowKind::Again => " again",
                RowKind::More => "more",
                RowKind::Asking => "asking",
                RowKind::Failed(e) => e,
                RowKind::None => "none",
            };
            format!("{}{name}{kind}", "  ".repeat(row.depth))
        };
        tree.rows().iter().map(text).collect()
    }

    fn row(tree: &CallTree, n: usize) -> RowId {
        tree.rows()[n].id
    }

    /// Callers of `refund`: a, b.
    fn tree() -> CallTree {
        let mut tree = CallTree::new(call("refund"), Direction::Callers);
        tree.answer(CallTree::ROOT, calls(&["a", "b"]));
        tree
    }

    #[test]
    fn a_level_goes_through_its_states() {
        let mut tree = CallTree::new(call("refund"), Direction::Callers);
        assert_eq!(shown(&tree), ["asking"]);
        assert_eq!(tree.summary(|_| false), None);
        assert_eq!(tree.toggle(CallTree::ROOT), None, "it is asked already");
        tree.answer(CallTree::ROOT, Err("slow".into()));
        assert_eq!(shown(&tree), ["slow"]);
        // The row that says so asks again.
        let failed = row(&tree, 0);
        assert_eq!(tree.toggle(failed).map(|c| &*c.name), Some("refund"));
        assert_eq!(shown(&tree), ["asking"]);
        tree.answer(CallTree::ROOT, calls(&["a", "b"]));
        assert_eq!(shown(&tree), ["a", "b"]);

        let a = row(&tree, 0);
        assert_eq!(tree.is_open(a), Some(false));
        assert_eq!(tree.toggle(a).map(|c| &*c.name), Some("a"));
        assert_eq!(shown(&tree), ["a", "  asking", "b"]);
        tree.answer(a, calls(&["c"]));
        assert_eq!(shown(&tree), ["a", "  c", "b"]);
        assert_eq!(tree.is_open(a), Some(true));
        // Folded and opened again without asking.
        assert_eq!(tree.toggle(a), None);
        assert_eq!(shown(&tree), ["a", "b"]);
        assert_eq!(tree.toggle(a), None);
        assert_eq!(shown(&tree), ["a", "  c", "b"]);
        // An answer nobody waits for is dropped.
        tree.answer(a, calls(&["x"]));
        tree.answer(row(&tree, 2), calls(&["x"]));
        assert_eq!(shown(&tree), ["a", "  c", "b"]);
        // No callers.
        let c = row(&tree, 1);
        tree.toggle(c);
        tree.answer(c, calls(&[]));
        assert_eq!(shown(&tree), ["a", "  c", "    none", "b"]);
        let none = row(&tree, 2);
        assert_eq!(tree.toggle(none), None);
        assert_eq!((tree.call(none), tree.is_open(none)), (None, None));
        assert_eq!(tree.parent(none), Some(c));
        assert_eq!(tree.parent(c), Some(a));
        assert_eq!(tree.parent(a), None);
    }

    #[test]
    fn a_function_above_itself_opens_no_further() {
        // It calls itself.
        let mut tree = CallTree::new(call("refund"), Direction::Callers);
        tree.answer(CallTree::ROOT, calls(&["refund", "a"]));
        assert_eq!(shown(&tree), ["refund again", "a"]);
        let again = row(&tree, 0);
        assert_eq!(tree.toggle(again), None);
        assert_eq!(tree.is_open(again), None);
        assert_eq!(shown(&tree), ["refund again", "a"]);
        // a and b call each other; beside itself is not above itself.
        let a = row(&tree, 1);
        tree.toggle(a);
        tree.answer(a, calls(&["b"]));
        let b = row(&tree, 2);
        tree.toggle(b);
        tree.answer(b, calls(&["a", "c"]));
        assert_eq!(
            shown(&tree),
            ["refund again", "a", "  b", "    a again", "    c"]
        );
    }

    #[test]
    fn more_than_the_limit_says_so() {
        let mut tree = CallTree::new(call("refund"), Direction::Called);
        let mut many = calls(&["a"]).unwrap();
        many.more = true;
        tree.answer(CallTree::ROOT, Ok(many));
        assert_eq!(shown(&tree), ["a", "more"]);
        // F4 passes over it.
        tree.select_beside(false);
        tree.select_beside(true);
        assert_eq!(tree.selected(), Some(row(&tree, 1)));
        assert_eq!(tree.step(true), Some(row(&tree, 0)));
    }

    #[test]
    fn f4_goes_over_the_rows_shown_and_opens_none() {
        let mut tree = tree();
        let a = row(&tree, 0);
        tree.toggle(a);
        tree.answer(a, calls(&["c"]));
        let step = |tree: &mut CallTree, forward| {
            let to = tree.step(forward).unwrap();
            assert_eq!(tree.open(to).unwrap().line, 5, "the first call");
            tree.opened().unwrap().0.name.clone()
        };
        let names: Vec<_> = (0..4).map(|_| step(&mut tree, true)).collect();
        assert_eq!(names, ["a", "c", "b", "a"]);
        assert_eq!(step(&mut tree, false), "b");
        assert_eq!(tree.opened().map(|(_, n, of)| (n, of)), Some((3, 3)));
        assert_eq!(shown(&tree), ["a", "  c", "b"]);
        // Folded, c is passed over; a selected row not open yet is next.
        tree.toggle(a);
        tree.select(a);
        assert_eq!(step(&mut tree, true), "a");
        assert_eq!(step(&mut tree, true), "b");
        let mut none = CallTree::new(call("refund"), Direction::Callers);
        assert_eq!(none.step(true), None);
    }

    #[test]
    fn the_selection_stays_when_a_row_above_opens() {
        let mut tree = tree();
        let (a, b) = (row(&tree, 0), row(&tree, 1));
        tree.select(b);
        tree.toggle(a);
        tree.answer(a, calls(&["c", "d"]));
        assert_eq!(tree.selected(), Some(b));
        tree.select_beside(false);
        assert_eq!(tree.selected(), Some(row(&tree, 2)));
        // Hidden with its level, it gives way to the row folded.
        tree.toggle(a);
        assert_eq!(tree.selected(), Some(a));
        tree.toggle(a);
        tree.select(row(&tree, 2));
        tree.collapse_all();
        assert_eq!(shown(&tree), ["a", "b"]);
        assert_eq!(tree.selected(), Some(a));
    }

    #[test]
    fn the_summary_counts_the_first_level() {
        let mut tree = tree();
        let a = row(&tree, 0);
        tree.toggle(a);
        tree.answer(a, calls(&["c"]));
        let changed = |p: &Path| p.ends_with("a.rs");
        assert_eq!(tree.summary(changed), Some((2, 1)));
    }

    #[test]
    fn the_direct_calls_are_those_of_the_first_level() {
        let waiting = CallTree::new(call("refund"), Direction::Callers);
        assert_eq!(waiting.direct(), None);
        let mut tree = tree();
        let a = row(&tree, 0);
        tree.toggle(a);
        tree.answer(a, calls(&["c"]));
        let names = |tree: &CallTree| {
            let (calls, more) = tree.direct().unwrap();
            let names: Vec<String> = calls.iter().map(|c| c.name.clone()).collect();
            (names, more)
        };
        assert_eq!(names(&tree), (vec!["a".into(), "b".into()], false));
        tree.collapse_all();
        assert_eq!(names(&tree), (vec!["a".into(), "b".into()], false));
        let mut many = CallTree::new(call("refund"), Direction::Callers);
        let answer = calls(&["a"]).map(|c| Calls { more: true, ..c });
        many.answer(CallTree::ROOT, answer);
        assert!(many.direct().unwrap().1);
    }
}
