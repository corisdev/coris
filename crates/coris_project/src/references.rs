//! The list of the References tab (`019` US5): places of one symbol grouped
//! by file, with a selection the arrow keys move, dismissed rows, and the
//! place that is open in the editor. It knows nothing about the screen.

use std::ops::Range;
use std::path::PathBuf;

use crate::listing::{Listing, Subject};
use crate::search::{FileResult, LineMatch};

/// What was asked of a language server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedKind {
    References,
    Definitions,
    TypeDefinitions,
    Implementations,
    /// Who calls a function, and what it calls (`078`).
    Callers,
    Called,
}

impl AskedKind {
    /// One place of the list, as a sentence begins: "Reference".
    pub fn one(self) -> &'static str {
        match self {
            Self::References => "Reference",
            Self::Definitions => "Definition",
            Self::TypeDefinitions => "Type definition",
            Self::Implementations => "Implementation",
            Self::Callers => "Caller",
            Self::Called => "Call",
        }
    }

    /// The words before the symbol's name: "References to".
    pub fn heading(self) -> &'static str {
        match self {
            Self::References => "References to",
            Self::Definitions => "Definitions of",
            Self::TypeDefinitions => "Type definitions of",
            Self::Implementations => "Implementations of",
            Self::Callers => "Callers of",
            Self::Called => "Called by",
        }
    }
}

/// A question that gave a list, to ask it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub kind: AskedKind,
    pub name: String,
    pub path: PathBuf,
    /// Zero-based line and character column of the cursor.
    pub line: u32,
    pub column: u32,
}

/// One place of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The folder's name and root, and the file under it.
    pub folder: String,
    pub root: PathBuf,
    pub rel: PathBuf,
    /// Zero-based line and character column.
    pub line: u32,
    pub column: u32,
    /// The line, and the bytes of the symbol in it.
    pub text: String,
    pub hit: Range<usize>,
    /// Outside every workspace folder.
    pub read_only: bool,
}

#[derive(Debug)]
pub struct Reference {
    id: usize,
    pub place: Place,
}

#[derive(Debug)]
pub struct ReferenceFile {
    id: usize,
    pub collapsed: bool,
    /// Never empty.
    pub references: Vec<Reference>,
}

impl ReferenceFile {
    /// A place in the file: its folder and path are the file's.
    pub fn place(&self) -> &Place {
        &self.references[0].place
    }
}

/// A row on screen: a file, or a reference of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    File(usize),
    Reference(usize, usize),
}

#[derive(Debug, Default)]
pub struct ReferenceList {
    files: Vec<ReferenceFile>,
    /// Ids, which stay the same when rows above are dismissed.
    selected: Option<usize>,
    opened: Option<usize>,
}

impl ReferenceList {
    /// Groups `places` by file, in the order they come.
    pub fn new(places: Vec<Place>) -> Self {
        let mut files: Vec<ReferenceFile> = Vec::new();
        for (n, place) in places.into_iter().enumerate() {
            let reference = Reference { id: 2 * n, place };
            let place = &reference.place;
            let same =
                |f: &&mut ReferenceFile| f.place().root == place.root && f.place().rel == place.rel;
            match files.iter_mut().find(same) {
                Some(file) => file.references.push(reference),
                None => files.push(ReferenceFile {
                    id: 2 * n + 1,
                    collapsed: false,
                    references: vec![reference],
                }),
            }
        }
        Self {
            files,
            ..Self::default()
        }
    }

    pub fn files(&self) -> &[ReferenceFile] {
        &self.files
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// How many references the list holds.
    pub fn len(&self) -> usize {
        self.files.iter().map(|f| f.references.len()).sum()
    }

    /// A copy of the list (`080`): places on one line are one line of it.
    /// `first`: the list was cut.
    pub fn listing(&self, asked: &Asked, first: bool) -> Listing {
        let subject = Subject::Symbol {
            heading: asked.kind.heading(),
            name: asked.name.clone(),
        };
        let mut listing = Listing::new(subject, Vec::new());
        listing.first = first;
        for file in &self.files {
            let place = file.place();
            let known = listing.folders.iter().position(|(_, r)| *r == place.root);
            let folder = known.unwrap_or_else(|| {
                let folder = (place.folder.clone(), place.root.clone());
                listing.folders.push(folder);
                listing.folders.len() - 1
            });
            let mut lines: Vec<(&Place, Vec<Range<usize>>)> = Vec::new();
            for place in file.references.iter().map(|r| &r.place) {
                match lines.iter_mut().find(|(p, _)| p.line == place.line) {
                    Some((_, hits)) => hits.push(place.hit.clone()),
                    None => lines.push((place, vec![place.hit.clone()])),
                }
            }
            let line = |(place, mut hits): (&Place, Vec<Range<usize>>)| {
                hits.sort_by_key(|hit| hit.start);
                LineMatch::of(place.line, place.column, &place.text, hits)
            };
            let result = FileResult {
                path: place.rel.clone(),
                matches: lines.into_iter().map(line).collect(),
            };
            listing.files.push((folder, result));
        }
        listing
    }

    /// The rows on screen.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        for (f, file) in self.files.iter().enumerate() {
            rows.push(Row::File(f));
            if !file.collapsed {
                rows.extend((0..file.references.len()).map(|r| Row::Reference(f, r)));
            }
        }
        rows
    }

    fn id(&self, row: Row) -> usize {
        match row {
            Row::File(f) => self.files[f].id,
            Row::Reference(f, r) => self.files[f].references[r].id,
        }
    }

    pub fn selected(&self) -> Option<Row> {
        let id = self.selected?;
        self.rows().into_iter().find(|r| self.id(*r) == id)
    }

    pub fn select(&mut self, row: Row) {
        self.selected = Some(self.id(row));
    }

    /// Selects the row `down` or up from the selected one; the first row
    /// when there is none.
    pub fn select_beside(&mut self, down: bool) {
        let rows = self.rows();
        let at = self
            .selected()
            .and_then(|s| rows.iter().position(|r| *r == s));
        let to = match at {
            None => 0,
            Some(at) if down => (at + 1).min(rows.len() - 1),
            Some(at) => at.saturating_sub(1),
        };
        if let Some(row) = rows.get(to) {
            self.select(*row);
        }
    }

    /// Selects `file` and shows or hides its references.
    pub fn toggle(&mut self, file: usize) {
        self.select(Row::File(file));
        self.files[file].collapsed = !self.files[file].collapsed;
    }

    pub fn collapse_all(&mut self) {
        // A reference that is hidden now cannot stay selected.
        if let Some(Row::Reference(f, _)) = self.selected() {
            self.select(Row::File(f));
        }
        for file in &mut self.files {
            file.collapsed = true;
        }
    }

    /// Selects a reference and takes it as the one the editor shows.
    pub fn open(&mut self, file: usize, reference: usize) -> &Place {
        let reference = &self.files[file].references[reference];
        self.selected = Some(reference.id);
        self.opened = Some(reference.id);
        &reference.place
    }

    /// The reference after (or before) the selected one, wrapping at the
    /// ends; its file unfolds. A selected reference that is not open yet is
    /// itself the next one, so dismissing a row skips none.
    pub fn step(&mut self, forward: bool) -> Option<(usize, usize)> {
        let all: Vec<(usize, usize)> = (self.files.iter().enumerate())
            .flat_map(|(f, file)| (0..file.references.len()).map(move |r| (f, r)))
            .collect();
        let count = all.len();
        if count == 0 {
            return None;
        }
        // The first reference at or after the selection, and whether going
        // forward leaves it.
        let (at, leave) = match self.selected() {
            None => (0, false),
            Some(Row::File(f)) => (all.iter().position(|a| *a == (f, 0)).unwrap_or(0), false),
            Some(Row::Reference(f, r)) => (
                all.iter().position(|a| *a == (f, r)).unwrap_or(0),
                self.opened == self.selected,
            ),
        };
        let to = match (forward, leave) {
            (true, true) => (at + 1) % count,
            (true, false) => at,
            (false, _) => (at + count - 1) % count,
        };
        self.files[all[to].0].collapsed = false;
        Some(all[to])
    }

    /// Takes a reference, or a file with all of its own, off the list. The
    /// row that takes the place of a selected one is selected.
    pub fn dismiss(&mut self, row: Row) {
        let before = self.selected().map(|s| (s, self.id(s)));
        let at = self.rows().iter().position(|r| *r == row);
        match row {
            Row::File(f) => {
                self.files.remove(f);
            }
            Row::Reference(f, r) => {
                self.files[f].references.remove(r);
                if self.files[f].references.is_empty() {
                    self.files.remove(f);
                }
            }
        }
        let rows = self.rows();
        let kept = before.is_some_and(|(_, id)| rows.iter().any(|r| self.id(*r) == id));
        if before.is_some() && !kept {
            let to = at.unwrap_or(0).min(rows.len().saturating_sub(1));
            self.selected = rows.get(to).map(|r| self.id(*r));
        }
    }

    /// The open reference and its number among all, from 1.
    pub fn opened(&self) -> Option<(&Place, usize)> {
        let id = self.opened?;
        self.files
            .iter()
            .flat_map(|f| &f.references)
            .enumerate()
            .find(|(_, r)| r.id == id)
            .map(|(n, r)| (&r.place, n + 1))
    }
}

/// The places a peek shows one at a time, and those of the peeks it was
/// opened from (`078`). Never without a place.
#[derive(Debug)]
pub struct Peek {
    pub asked: Asked,
    list: ReferenceList,
    before: Vec<(Asked, ReferenceList)>,
}

impl Peek {
    /// The first place shows; `None` without any.
    pub fn new(asked: Asked, places: Vec<Place>) -> Option<Self> {
        Some(Self {
            asked,
            list: Self::first(places)?,
            before: Vec::new(),
        })
    }

    fn first(places: Vec<Place>) -> Option<ReferenceList> {
        let mut list = ReferenceList::new(places);
        if list.is_empty() {
            return None;
        }
        list.open(0, 0);
        Some(list)
    }

    pub fn list(&self) -> &ReferenceList {
        &self.list
    }

    /// Shows the answer of a question asked inside the peek; nothing without
    /// a place.
    pub fn go_into(&mut self, asked: Asked, places: Vec<Place>) {
        if let Some(list) = Self::first(places) {
            let asked = std::mem::replace(&mut self.asked, asked);
            let list = std::mem::replace(&mut self.list, list);
            self.before.push((asked, list));
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.before.is_empty()
    }

    /// The peek before this one, at the place it showed.
    pub fn back(&mut self) -> bool {
        let Some((asked, list)) = self.before.pop() else {
            return false;
        };
        (self.asked, self.list) = (asked, list);
        true
    }

    /// The place shown.
    pub fn place(&self) -> &Place {
        let opened = self.list.opened().map(|(place, _)| place);
        opened.unwrap_or_else(|| self.list.files[0].place())
    }

    /// Shows a place of the list.
    pub fn open(&mut self, file: usize, reference: usize) {
        self.list.open(file, reference);
    }

    /// Shows the place below or above; it stops at the ends.
    pub fn step(&mut self, down: bool) {
        let ends = match down {
            true => self
                .list
                .opened()
                .is_some_and(|(_, n)| n == self.list.len()),
            false => self.list.opened().is_some_and(|(_, n)| n == 1),
        };
        if !ends && let Some((file, reference)) = self.list.step(down) {
            self.list.open(file, reference);
        }
    }

    /// What the References tab lists in place of the peek.
    pub fn into_list(self) -> (Asked, Vec<Place>) {
        let references = self.list.files.into_iter().flat_map(|f| f.references);
        (self.asked, references.map(|r| r.place).collect())
    }
}

/// Where `name` stands as a whole word in `text`, nearest to `offset`: the
/// text may have changed since the question was asked there.
pub fn nearest_word(text: &str, offset: usize, name: &str) -> Option<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if name.is_empty() {
        return None;
    }
    text.match_indices(name)
        .map(|(at, _)| at)
        .filter(|at| {
            !text[..*at].chars().next_back().is_some_and(is_word)
                && !text[at + name.len()..].chars().next().is_some_and(is_word)
        })
        .min_by_key(|at| {
            if (*at..=at + name.len()).contains(&offset) {
                0
            } else {
                at.abs_diff(offset)
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_its_words() {
        use AskedKind::*;
        let words = [
            References,
            Definitions,
            TypeDefinitions,
            Implementations,
            Callers,
            Called,
        ]
        .map(|kind| (kind.heading(), kind.one()));
        assert_eq!(
            words,
            [
                ("References to", "Reference"),
                ("Definitions of", "Definition"),
                ("Type definitions of", "Type definition"),
                ("Implementations of", "Implementation"),
                ("Callers of", "Caller"),
                ("Called by", "Call"),
            ]
        );
    }

    fn place(rel: &str, line: u32) -> Place {
        Place {
            folder: "api".into(),
            root: "/api".into(),
            rel: rel.into(),
            line,
            column: 0,
            text: "refund()".into(),
            hit: 0..6,
            read_only: false,
        }
    }

    /// a.rs: 1; b.rs: 2, 3; c.rs: 4.
    fn list() -> ReferenceList {
        ReferenceList::new(vec![
            place("a.rs", 1),
            place("b.rs", 2),
            place("c.rs", 4),
            place("b.rs", 3),
        ])
    }

    /// Steps, opens what it gives and returns its line.
    fn step(list: &mut ReferenceList, forward: bool) -> u32 {
        let (f, r) = list.step(forward).unwrap();
        list.open(f, r).line
    }

    #[test]
    fn places_group_by_file_in_their_order() {
        let list = list();
        assert_eq!((list.len(), list.files().len()), (4, 3));
        assert_eq!(list.files()[1].place().rel, PathBuf::from("b.rs"));
        assert_eq!(list.rows().len(), 7);
        assert_eq!(list.rows()[4], Row::Reference(1, 1));
    }

    #[test]
    fn stepping_wraps_and_unfolds() {
        let mut list = list();
        list.collapse_all();
        assert_eq!(list.rows().len(), 3);
        let lines: Vec<u32> = (0..5).map(|_| step(&mut list, true)).collect();
        assert_eq!(lines, [1, 2, 3, 4, 1]);
        assert_eq!(list.rows().len(), 7);
        assert_eq!(step(&mut list, false), 4);
        assert_eq!(list.opened().unwrap().1, 4);
        assert!(ReferenceList::default().step(true).is_none());
    }

    #[test]
    fn a_dismissed_row_leaves_its_place_to_the_next_and_none_is_skipped() {
        let mut list = list();
        list.open(1, 0);
        list.dismiss(Row::Reference(1, 0));
        assert_eq!(list.opened(), None);
        assert_eq!(list.selected(), Some(Row::Reference(1, 0)));
        assert_eq!(step(&mut list, true), 3);
        assert_eq!(list.opened().unwrap().1, 2);
        // A row above goes: the open one is the first now.
        list.dismiss(Row::File(0));
        assert_eq!(list.opened().unwrap().1, 1);
        assert_eq!(list.selected(), Some(Row::Reference(0, 0)));
        // The last reference takes its file along; the last file, the list.
        list.dismiss(Row::Reference(0, 0));
        assert_eq!(list.files().len(), 1);
        list.dismiss(Row::File(0));
        assert!(list.is_empty());
        assert_eq!(list.selected(), None);
        list.select_beside(true);
        assert_eq!(list.selected(), None);
    }

    fn asked(name: &str) -> Asked {
        Asked {
            kind: AskedKind::References,
            name: name.into(),
            path: "/api/a.rs".into(),
            line: 0,
            column: 0,
        }
    }

    #[test]
    fn a_peek_steps_through_its_places_and_stops_at_the_ends() {
        assert!(Peek::new(asked("refund"), Vec::new()).is_none());
        let places = vec![place("a.rs", 1), place("b.rs", 2), place("a.rs", 3)];
        let mut peek = Peek::new(asked("refund"), places).unwrap();
        assert_eq!(peek.place().line, 1);
        peek.step(false);
        assert_eq!(peek.place().line, 1);
        // In the order of the list, which groups by file.
        let lines = [(); 3].map(|_| {
            peek.step(true);
            peek.place().line
        });
        assert_eq!(lines, [3, 2, 2]);
        peek.step(false);
        assert_eq!(peek.place().line, 3);
        peek.open(0, 0);
        let (asked, places) = peek.into_list();
        assert_eq!(asked.name, "refund");
        assert_eq!(places.iter().map(|p| p.line).collect::<Vec<_>>(), [1, 3, 2]);
    }

    #[test]
    fn a_peek_goes_back_to_the_places_it_showed() {
        let mut peek = Peek::new(asked("one"), vec![place("a.rs", 1), place("b.rs", 2)]).unwrap();
        assert!(!peek.back() && !peek.can_go_back());
        peek.step(true);
        peek.go_into(asked("two"), vec![place("c.rs", 3), place("c.rs", 4)]);
        peek.go_into(asked("none"), Vec::new());
        peek.step(true);
        peek.go_into(asked("three"), vec![place("d.rs", 5)]);
        assert_eq!((peek.place().line, peek.asked.name.as_str()), (5, "three"));
        assert!(peek.back());
        assert_eq!((peek.place().line, peek.asked.name.as_str()), (4, "two"));
        assert!(peek.back());
        assert_eq!((peek.place().line, peek.asked.name.as_str()), (2, "one"));
        assert!(!peek.back());
    }

    #[test]
    fn the_arrows_move_over_the_rows_shown() {
        let mut list = list();
        list.select_beside(true);
        assert_eq!(list.selected(), Some(Row::File(0)));
        list.toggle(0);
        list.select_beside(true);
        assert_eq!(list.selected(), Some(Row::File(1)));
        // F4 goes on from the file.
        assert_eq!(step(&mut list, true), 2);
        list.collapse_all();
        assert_eq!(list.selected(), Some(Row::File(1)));
        list.select_beside(true);
        list.select_beside(true);
        assert_eq!(list.selected(), Some(Row::File(2)));
    }

    #[test]
    fn the_word_is_found_again_after_an_edit() {
        let text = "// new\nfn refund() {}\nlet refunds = refund();";
        assert_eq!(nearest_word(text, 3, "refund"), Some(10));
        assert_eq!(nearest_word(text, 45, "refund"), Some(36));
        assert_eq!(nearest_word(text, 16, "refund"), Some(10));
        assert_eq!(nearest_word(text, 0, "gone"), None);
        assert_eq!(nearest_word(text, 0, ""), None);
    }

    #[test]
    fn a_listing_joins_the_places_of_a_line() {
        let asked = Asked {
            kind: AskedKind::References,
            name: "refund".into(),
            path: "/api/a.rs".into(),
            line: 0,
            column: 0,
        };
        let on_line = |hit: Range<usize>| Place {
            text: "refund(refund)".into(),
            hit,
            ..place("b.rs", 2)
        };
        let outside = Place {
            folder: "lib".into(),
            root: "/usr/lib".into(),
            read_only: true,
            ..place("std.rs", 9)
        };
        let places = vec![on_line(7..13), outside, on_line(0..6), place("b.rs", 5)];
        let listing = ReferenceList::new(places).listing(&asked, false);
        assert_eq!(
            listing.folders,
            [
                ("api".into(), "/api".into()),
                ("lib".into(), "/usr/lib".into())
            ]
        );
        assert_eq!((listing.count(), listing.files.len()), (4, 2));
        let (folder, b) = &listing.files[0];
        assert_eq!((*folder, b.matches.len()), (0, 2));
        assert_eq!(b.matches[0].ranges, [0..6, 7..13]);
        assert_eq!(listing.files[1].0, 1);
        assert_eq!(listing.heading(), "References to refund: 4 in 2 files");
    }
}
