//! The list of results of a search (`specs/010-search`, `072` R10): folders,
//! files and match lines, as a list or a tree, folded or not; which row is
//! selected; and what Dismiss and a replacement leave of it. It knows nothing
//! of the screen.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::listing::{Listing, Subject};
use crate::replace::{LineOutcome, Listed};
use crate::search::{FileResult, LineMatch, Request, TreeNode, result_tree};

/// View as List or View as Tree (`010` US4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    List,
    Tree,
}

/// A match line. Its id stays the same when rows above it go.
#[derive(Debug)]
pub struct ResultLine {
    id: usize,
    pub found: LineMatch,
}

#[derive(Debug)]
pub struct ResultFile {
    id: usize,
    /// Relative to the folder.
    pub rel: PathBuf,
    pub lines: Vec<ResultLine>,
    pub collapsed: bool,
}

impl ResultFile {
    /// The matches of the file, also those a cut line does not show.
    pub fn count(&self) -> usize {
        self.lines.iter().map(|l| l.found.count).sum()
    }
}

#[derive(Debug)]
pub struct ResultFolder {
    pub name: String,
    pub root: PathBuf,
    pub files: Vec<ResultFile>,
    pub collapsed: bool,
}

/// A directory row of the tree: its folder, path and text, and its matches.
#[derive(Debug)]
pub struct ResultDir {
    pub folder: usize,
    pub rel: PathBuf,
    pub label: String,
    pub count: usize,
}

/// A row on screen, by its place in the list now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Folder(usize),
    /// For [`ResultList::dir`].
    Dir(usize),
    File(usize, usize),
    Match(usize, usize, usize),
}

/// A row by what stays the same while the list changes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Key {
    Folder(usize),
    Dir(usize, PathBuf),
    /// A file or a match line.
    Id(usize),
}

/// The lines of one file to replace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLines {
    pub root: PathBuf,
    pub rel: PathBuf,
    pub lines: Vec<Listed>,
}

impl FileLines {
    pub fn path(&self) -> PathBuf {
        self.root.join(&self.rel)
    }
}

/// What a replacement did in one file.
#[derive(Clone, Debug)]
pub struct Settled {
    pub path: PathBuf,
    pub listed: Vec<Listed>,
    /// One for each of `listed`.
    pub outcomes: Vec<LineOutcome>,
}

#[derive(Debug, Default)]
pub struct ResultList {
    folders: Vec<ResultFolder>,
    view: View,
    /// Folded directories of the tree: folder index and path.
    folded: HashSet<(usize, PathBuf)>,
    dirs: Vec<ResultDir>,
    /// The rows on screen, each with its depth.
    rows: Vec<(Row, usize)>,
    total: usize,
    selected: Option<Key>,
    next_id: usize,
}

/// The tree rows of a folder's files (View as Tree).
fn tree_of(folder: &ResultFolder) -> Vec<TreeNode> {
    let paths: Vec<&Path> = folder.files.iter().map(|f| f.rel.as_path()).collect();
    result_tree(&paths)
}

impl ResultList {
    /// An empty list over these folders: name and root.
    pub fn new(folders: Vec<(String, PathBuf)>, view: View) -> Self {
        Self {
            folders: folders
                .into_iter()
                .map(|(name, root)| ResultFolder {
                    name,
                    root,
                    files: Vec::new(),
                    collapsed: false,
                })
                .collect(),
            view,
            ..Self::default()
        }
    }

    /// Takes in found files, each with the index of its folder; they are
    /// kept in path order. The selection stays on its row.
    pub fn add(&mut self, found: Vec<(usize, FileResult)>) {
        for (ix, result) in found {
            let Some(folder) = self.folders.get_mut(ix) else {
                continue;
            };
            let mut id = || {
                self.next_id += 1;
                self.next_id
            };
            let at = folder
                .files
                .binary_search_by(|f| f.rel.cmp(&result.path))
                .unwrap_or_else(|at| at);
            let file = ResultFile {
                id: id(),
                rel: result.path,
                lines: result
                    .matches
                    .into_iter()
                    .map(|found| ResultLine { id: id(), found })
                    .collect(),
                collapsed: false,
            };
            folder.files.insert(at, file);
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.rows.clear();
        self.dirs.clear();
        self.total = 0;
        for (fi, folder) in self.folders.iter().enumerate() {
            self.total += folder.files.iter().map(ResultFile::count).sum::<usize>();
            if folder.files.is_empty() {
                continue;
            }
            self.rows.push((Row::Folder(fi), 0));
            if folder.collapsed {
                continue;
            }
            let file_rows = |rows: &mut Vec<(Row, usize)>, i: usize, depth: usize| {
                let file = &folder.files[i];
                rows.push((Row::File(fi, i), depth));
                if !file.collapsed {
                    rows.extend((0..file.lines.len()).map(|m| (Row::Match(fi, i, m), depth + 1)));
                }
            };
            if self.view == View::List {
                for i in 0..folder.files.len() {
                    file_rows(&mut self.rows, i, 1);
                }
                continue;
            }
            // Under a folded directory, rows deeper than it are hidden.
            let mut folded_at = None;
            for node in tree_of(folder) {
                let depth = match &node {
                    TreeNode::Dir { depth, .. } | TreeNode::File { depth, .. } => *depth,
                };
                if folded_at.is_some_and(|at| depth > at) {
                    continue;
                }
                folded_at = None;
                match node {
                    TreeNode::Dir { rel, label, depth } => {
                        let under = folder.files.iter().filter(|f| f.rel.starts_with(&rel));
                        let count = under.map(ResultFile::count).sum();
                        if self.folded.contains(&(fi, rel.clone())) {
                            folded_at = Some(depth);
                        }
                        self.rows.push((Row::Dir(self.dirs.len()), depth + 1));
                        self.dirs.push(ResultDir {
                            folder: fi,
                            rel,
                            label,
                            count,
                        });
                    }
                    TreeNode::File { index, depth } => file_rows(&mut self.rows, index, depth + 1),
                }
            }
        }
    }

    /// The rows on screen, each with its depth.
    pub fn rows(&self) -> &[(Row, usize)] {
        &self.rows
    }

    pub fn folder(&self, folder: usize) -> &ResultFolder {
        &self.folders[folder]
    }

    pub fn file(&self, folder: usize, file: usize) -> &ResultFile {
        &self.folders[folder].files[file]
    }

    pub fn dir(&self, dir: usize) -> &ResultDir {
        &self.dirs[dir]
    }

    /// Whether what is under a folder, directory or file row shows.
    pub fn is_open(&self, row: Row) -> bool {
        match row {
            Row::Folder(fi) => !self.folders[fi].collapsed,
            Row::Dir(d) => {
                let dir = &self.dirs[d];
                !self.folded.contains(&(dir.folder, dir.rel.clone()))
            }
            Row::File(fi, i) => !self.folders[fi].files[i].collapsed,
            Row::Match(..) => false,
        }
    }

    /// The matches in the list.
    pub fn total(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    pub fn file_count(&self) -> usize {
        self.folders.iter().map(|f| f.files.len()).sum()
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.rebuild();
    }

    /// Folds or unfolds a folder, directory or file.
    pub fn toggle(&mut self, row: Row) {
        match row {
            Row::Folder(fi) => self.folders[fi].collapsed ^= true,
            Row::Dir(d) => {
                let dir = &self.dirs[d];
                let at = (dir.folder, dir.rel.clone());
                if !self.folded.remove(&at) {
                    self.folded.insert(at);
                }
            }
            Row::File(fi, i) => self.folders[fi].files[i].collapsed ^= true,
            Row::Match(..) => return,
        }
        self.rebuild();
    }

    fn has_many_folders(&self) -> bool {
        self.folders.iter().filter(|f| !f.files.is_empty()).count() > 1
    }

    /// Whether any row that Collapse All folds is open (`010` FR-015).
    pub fn any_open(&self) -> bool {
        let many = self.has_many_folders();
        let shown = self.folders.iter().enumerate();
        shown.filter(|(_, f)| !f.files.is_empty()).any(|(fi, f)| {
            (many && !f.collapsed)
                || f.files.iter().any(|f| !f.collapsed)
                || (self.view == View::Tree
                    && tree_of(f).iter().any(|n| {
                        matches!(n, TreeNode::Dir { rel, .. }
                            if !self.folded.contains(&(fi, rel.clone())))
                    }))
        })
    }

    /// Folds one level per call, as VS Code's `collapseDeepestExpandedLevel`
    /// (`010` US4-4): the files while a match line shows, then (Tree) the
    /// top-level rows with all under them, then everything. With one folder
    /// its row stays open: VS Code draws no such row.
    pub fn collapse_all(&mut self) {
        let many = self.has_many_folders();
        let tree = self.view == View::Tree;
        let files_level = (many || tree)
            && self
                .rows
                .iter()
                .any(|(row, _)| matches!(row, Row::Match(..)));
        // A row under a top-level row shows: depth 0 is the folder row.
        let first_level = tree && self.rows.iter().any(|(_, depth)| *depth >= 2);
        for (fi, folder) in self.folders.iter_mut().enumerate() {
            for file in &mut folder.files {
                file.collapsed = true;
            }
            if files_level {
                continue;
            }
            for node in tree_of(folder) {
                if let TreeNode::Dir { rel, .. } = node {
                    self.folded.insert((fi, rel));
                }
            }
            if !first_level {
                folder.collapsed = many;
            }
        }
        self.rebuild();
    }

    /// Opens every row.
    pub fn expand_all(&mut self) {
        for folder in &mut self.folders {
            folder.collapsed = false;
            for file in &mut folder.files {
                file.collapsed = false;
            }
        }
        self.folded.clear();
        self.rebuild();
    }

    fn key(&self, row: Row) -> Key {
        match row {
            Row::Folder(fi) => Key::Folder(fi),
            Row::Dir(d) => Key::Dir(self.dirs[d].folder, self.dirs[d].rel.clone()),
            Row::File(fi, i) => Key::Id(self.folders[fi].files[i].id),
            Row::Match(fi, i, m) => Key::Id(self.folders[fi].files[i].lines[m].id),
        }
    }

    /// The selected row, `None` also while it is folded away.
    pub fn selected(&self) -> Option<Row> {
        let key = self.selected.as_ref()?;
        let mut rows = self.rows.iter().map(|(row, _)| *row);
        rows.find(|row| self.key(*row) == *key)
    }

    pub fn select(&mut self, row: Row) {
        self.selected = Some(self.key(row));
    }

    fn position(&self, row: Row) -> Option<usize> {
        self.rows.iter().position(|(r, _)| *r == row)
    }

    /// Selects the row under or over the selected one; the first when there
    /// is none.
    pub fn select_beside(&mut self, down: bool) {
        let to = match self.selected().and_then(|row| self.position(row)) {
            None => 0,
            Some(at) if down => at + 1,
            Some(at) => at.saturating_sub(1),
        };
        if let Some((row, _)) = self.rows.get(to.min(self.rows.len().saturating_sub(1))) {
            self.select(*row);
        }
    }

    /// The Left and Right keys: folds or opens the selected row; Left on a
    /// row with nothing to fold goes to the row it is under.
    pub fn fold_selected(&mut self, open: bool) {
        let Some(row) = self.selected() else { return };
        if !matches!(row, Row::Match(..)) && self.is_open(row) != open {
            self.toggle(row);
        } else if !open && let Some(at) = self.position(row) {
            let depth = self.rows[at].1;
            if let Some((parent, _)) = self.rows[..at].iter().rev().find(|(_, d)| *d < depth) {
                self.select(*parent);
            }
        }
    }

    /// Every match line in the order of the rows, folded or not.
    fn all_matches(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for (fi, folder) in self.folders.iter().enumerate() {
            let files: Vec<usize> = match self.view {
                View::List => (0..folder.files.len()).collect(),
                View::Tree => tree_of(folder)
                    .into_iter()
                    .filter_map(|n| match n {
                        TreeNode::File { index, .. } => Some(index),
                        TreeNode::Dir { .. } => None,
                    })
                    .collect(),
            };
            for i in files {
                out.extend((0..folder.files[i].lines.len()).map(|m| Row::Match(fi, i, m)));
            }
        }
        out
    }

    /// Whether `row` is the row of `key` or under it.
    fn is_under(&self, row: Row, key: &Key) -> bool {
        let (Row::File(fi, i) | Row::Match(fi, i, _)) = row else {
            return self.key(row) == *key;
        };
        let file = &self.folders[fi].files[i];
        match key {
            Key::Folder(folder) => *folder == fi,
            Key::Dir(folder, rel) => *folder == fi && file.rel.starts_with(rel),
            Key::Id(id) => file.id == *id || self.key(row) == *key,
        }
    }

    /// The match after (or before) the selected one, wrapping at the ends.
    /// It is selected and the rows it is under open.
    pub fn step(&mut self, forward: bool) -> Option<Row> {
        let all = self.all_matches();
        let first = self
            .selected
            .as_ref()
            .and_then(|key| all.iter().position(|row| self.is_under(*row, key)));
        let on_match = first.is_some_and(|at| Some(self.key(all[at])) == self.selected);
        let to = match first {
            _ if all.is_empty() => return None,
            None if forward => 0,
            None => all.len() - 1,
            // Forward from a row that holds matches goes to its first one.
            Some(at) if forward && !on_match => at,
            Some(at) if forward => (at + 1) % all.len(),
            Some(at) => (at + all.len() - 1) % all.len(),
        };
        self.show(all[to]);
        Some(all[to])
    }

    /// Selects a match and opens the rows it is under.
    fn show(&mut self, row: Row) {
        self.select(row);
        if let Row::Match(fi, i, _) = row {
            let folder = &mut self.folders[fi];
            folder.collapsed = false;
            folder.files[i].collapsed = false;
            let rel = &folder.files[i].rel;
            self.folded
                .retain(|(f, dir)| *f != fi || !rel.starts_with(dir));
            self.rebuild();
        }
    }

    /// Takes a row and all under it off the list. When the selected row went
    /// with it, the row that takes its place is selected.
    pub fn dismiss(&mut self, row: Row) {
        let at = self.position(row);
        let gone = self.key(row);
        self.remove(|key, rel, fi| match &gone {
            Key::Folder(folder) => *folder == fi,
            Key::Dir(folder, dir) => *folder == fi && rel.starts_with(dir),
            Key::Id(id) => key.contains(id),
        });
        if self.selected.is_some() && self.selected().is_none() {
            let to = at.unwrap_or(0).min(self.rows.len().saturating_sub(1));
            self.selected = self.rows.get(to).map(|(row, _)| self.key(*row));
        }
    }

    /// Drops the lines that `gone` names by the ids of their file and
    /// themselves, their file's path and their folder; then files without
    /// lines.
    fn remove(&mut self, gone: impl Fn([usize; 2], &Path, usize) -> bool) {
        for (fi, folder) in self.folders.iter_mut().enumerate() {
            folder.files.retain_mut(|file| {
                file.lines
                    .retain(|line| !gone([file.id, line.id], &file.rel, fi));
                !file.lines.is_empty()
            });
        }
        self.rebuild();
    }

    /// The lines to replace under `row`, or in the whole list, by file. A
    /// file listed under two folders comes once.
    pub fn listed(&self, row: Option<Row>) -> Vec<FileLines> {
        let key = row.map(|row| self.key(row));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (fi, folder) in self.folders.iter().enumerate() {
            for (i, file) in folder.files.iter().enumerate() {
                let lines: Vec<Listed> = (0..file.lines.len())
                    .filter(|m| {
                        key.as_ref()
                            .is_none_or(|key| self.is_under(Row::Match(fi, i, *m), key))
                    })
                    .map(|m| Listed::from(&file.lines[m].found))
                    .collect();
                if !lines.is_empty() && seen.insert(folder.root.join(&file.rel)) {
                    out.push(FileLines {
                        root: folder.root.clone(),
                        rel: file.rel.clone(),
                        lines,
                    });
                }
            }
        }
        out
    }

    /// A copy of what is under `row`, or of the whole list, in the order of
    /// the view, folded or not (`080`). `first`: the list was cut.
    pub fn listing(&self, row: Option<Row>, asked: &Request, first: bool) -> Listing {
        let key = row.map(|row| self.key(row));
        let folders = self.folders.iter();
        let folders = folders.map(|f| (f.name.clone(), f.root.clone())).collect();
        let mut listing = Listing::new(Subject::Search(asked.clone()), folders);
        listing.first = first && row.is_none();
        let mut last = None;
        for row in self.all_matches() {
            let Row::Match(fi, i, m) = row else { continue };
            if key.as_ref().is_some_and(|key| !self.is_under(row, key)) {
                continue;
            }
            let file = &self.folders[fi].files[i];
            if last.replace((fi, i)) != Some((fi, i)) {
                let result = FileResult {
                    path: file.rel.clone(),
                    matches: Vec::new(),
                };
                listing.files.push((fi, result));
            }
            if let Some((_, result)) = listing.files.last_mut() {
                result.matches.push(file.lines[m].found.clone());
            }
        }
        listing
    }

    /// After a replacement: replaced lines leave the list, and the lines
    /// left in a file move down by those added above them. When the selected
    /// match went, the next one is selected.
    pub fn settle(&mut self, files: &[Settled]) {
        let before = self.all_matches();
        let after_selected: Vec<Key> = match &self.selected {
            Some(key) => before
                .iter()
                .skip_while(|row| self.key(**row) != *key)
                .map(|row| self.key(*row))
                .collect(),
            None => Vec::new(),
        };
        let mut gone = HashSet::new();
        for settled in files {
            for folder in &mut self.folders {
                let Ok(rel) = settled.path.strip_prefix(&folder.root) else {
                    continue;
                };
                let Ok(i) = folder.files.binary_search_by(|f| f.rel.as_path().cmp(rel)) else {
                    continue;
                };
                let mut results = settled.listed.iter().zip(&settled.outcomes).peekable();
                let mut added = 0;
                for line in &mut folder.files[i].lines {
                    let number = line.found.line;
                    while let Some((listed, outcome)) = results.next_if(|(l, _)| l.line <= number) {
                        if let LineOutcome::Replaced { added: more, .. } = outcome {
                            if listed.line == number {
                                gone.insert(line.id);
                                line.found.line += added;
                            }
                            added += *more as u32;
                        }
                    }
                    if !gone.contains(&line.id) {
                        line.found.line += added;
                    }
                }
            }
        }
        self.remove(|[_, line], _, _| gone.contains(&line));
        if !after_selected.is_empty() {
            let left: HashSet<usize> = (self.folders.iter().flat_map(|f| &f.files))
                .flat_map(|f| f.lines.iter().map(|l| l.id))
                .collect();
            let next = after_selected
                .into_iter()
                .find(|key| matches!(key, Key::Id(id) if left.contains(id)));
            self.selected = next.or_else(|| self.all_matches().first().map(|row| self.key(*row)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Query;

    /// A list over one folder, `/p`, with these files.
    fn list(files: &[(&str, &str)], view: View) -> ResultList {
        let mut list = ResultList::new(vec![("p".into(), "/p".into())], view);
        list.add(files.iter().map(|(p, t)| (0, found(p, t))).collect());
        list
    }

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

    /// Each row as text, the selected one starting with `>`.
    fn show(list: &ResultList) -> Vec<String> {
        let selected = list.selected();
        list.rows()
            .iter()
            .map(|(row, depth)| {
                let text = match *row {
                    Row::Folder(fi) => list.folder(fi).name.clone(),
                    Row::Dir(d) => format!("{}/ {}", list.dir(d).label, list.dir(d).count),
                    Row::File(fi, i) => list.file(fi, i).rel.display().to_string(),
                    Row::Match(fi, i, m) => list.file(fi, i).lines[m].found.line.to_string(),
                };
                let mark = if selected == Some(*row) { ">" } else { "" };
                format!("{mark}{}{text}", " ".repeat(*depth))
            })
            .collect()
    }

    const FILES: &[(&str, &str)] = &[("top", "x"), ("a/b/two", "x x\n\nx"), ("a/one", "x")];

    fn row_of(list: &ResultList, text: &str) -> Row {
        let at = show(list)
            .iter()
            .position(|r| r.trim_matches(['>', ' ']) == text)
            .unwrap();
        list.rows()[at].0
    }

    #[test]
    fn a_list_and_a_tree_show_their_rows() {
        let mut l = list(FILES, View::List);
        let rows = [
            "p", " a/b/two", "  0", "  2", " a/one", "  0", " top", "  0",
        ];
        assert_eq!(show(&l), rows);
        assert_eq!((l.total(), l.file_count()), (5, 3));
        l.set_view(View::Tree);
        assert_eq!(
            show(&l),
            [
                "p",
                " a/ 4",
                "  b/ 3",
                "   a/b/two",
                "    0",
                "    2",
                "  a/one",
                "   0",
                " top",
                "  0"
            ]
        );
        l.toggle(row_of(&l, "a/ 4"));
        assert_eq!(show(&l), ["p", " a/ 4", " top", "  0"]);
        assert!(l.any_open());
        l.expand_all();
        assert_eq!(l.rows().len(), 10);
        l.collapse_all();
        assert!(!l.rows().iter().any(|(r, _)| matches!(r, Row::Match(..))));
        l.collapse_all();
        assert_eq!(show(&l), ["p", " a/ 4", " top"]);
        assert!(!l.any_open());
    }

    #[test]
    fn the_selection_stays_on_its_row_while_files_come_in() {
        let mut l = list(&[("m", "x\nx")], View::List);
        l.select(Row::Match(0, 0, 1));
        l.add(vec![(0, found("a", "x")), (0, found("z", "x"))]);
        assert_eq!(l.selected(), Some(Row::Match(0, 1, 1)));
        l.select(Row::File(0, 1));
        l.add(vec![(0, found("b", "x"))]);
        assert_eq!(l.selected(), Some(Row::File(0, 2)));
    }

    #[test]
    fn keys_move_fold_and_go_to_the_parent() {
        let mut l = list(FILES, View::Tree);
        l.select_beside(true);
        assert_eq!(l.selected(), Some(Row::Folder(0)));
        l.select_beside(false);
        assert_eq!(l.selected(), Some(Row::Folder(0)));
        l.select(row_of(&l, "2"));
        l.fold_selected(false);
        assert_eq!(l.selected(), Some(row_of(&l, "a/b/two")));
        l.fold_selected(false);
        assert!(!l.is_open(l.selected().unwrap()));
        l.fold_selected(false);
        assert_eq!(l.selected(), Some(row_of(&l, "b/ 3")));
        l.fold_selected(false);
        assert!(!l.is_open(row_of(&l, "b/ 3")));
        l.fold_selected(true);
        assert!(l.is_open(row_of(&l, "b/ 3")));
        for _ in 0..20 {
            l.select_beside(true);
        }
        assert_eq!(show(&l).last().unwrap(), ">  0");
    }

    #[test]
    fn stepping_follows_the_rows_wraps_and_opens_them() {
        let mut l = list(FILES, View::Tree);
        l.collapse_all();
        l.collapse_all();
        assert_eq!(l.step(true), Some(Row::Match(0, 0, 0)));
        assert_eq!(l.selected(), Some(Row::Match(0, 0, 0)));
        assert_eq!(l.step(false), Some(Row::Match(0, 2, 0)), "wraps");
        assert_eq!(l.step(true), Some(Row::Match(0, 0, 0)));
        // From a file, its first match.
        l.select(Row::File(0, 1));
        assert_eq!(l.step(true), Some(Row::Match(0, 1, 0)));
        assert_eq!(ResultList::default().step(true), None);
    }

    #[test]
    fn dismiss_takes_what_is_under_a_row_and_selects_what_follows() {
        let mut l = list(FILES, View::List);
        l.select(Row::Match(0, 0, 0));
        l.dismiss(Row::Match(0, 0, 0));
        assert_eq!(show(&l)[1..4], [" a/b/two", ">  2", " a/one"]);
        assert_eq!(l.total(), 3);
        // The last line of a file takes the file with it.
        l.dismiss(Row::Match(0, 0, 0));
        assert_eq!(show(&l), ["p", " a/one", ">  0", " top", "  0"]);
        // Another row than the selected one.
        l.dismiss(Row::File(0, 1));
        assert_eq!(show(&l), ["p", " a/one", ">  0"]);
        // The last row: the one before it.
        l.dismiss(Row::Match(0, 0, 0));
        assert!(show(&l).is_empty() && l.is_empty());

        let mut l = list(FILES, View::Tree);
        l.select(row_of(&l, "a/ 4"));
        l.dismiss(row_of(&l, "a/ 4"));
        assert_eq!(show(&l), ["p", "> top", "  0"]);
        l.dismiss(Row::Folder(0));
        assert!(l.is_empty() && l.selected().is_none());
    }

    #[test]
    fn what_is_listed_leaves_out_the_dismissed() {
        let mut l = list(FILES, View::Tree);
        let names = |l: &ResultList, row| -> Vec<(String, usize)> {
            let files = l.listed(row).into_iter();
            files
                .map(|f| {
                    let n = f.lines.iter().map(|l| l.count).sum();
                    (f.rel.display().to_string(), n)
                })
                .collect()
        };
        let two = |n| ("a/b/two".to_owned(), n);
        assert_eq!(names(&l, None).len(), 3);
        assert_eq!(names(&l, Some(row_of(&l, "b/ 3"))), [two(3)]);
        assert_eq!(names(&l, Some(Row::File(0, 0))), [two(3)]);
        assert_eq!(names(&l, Some(Row::Match(0, 0, 0))), [two(2)]);
        l.dismiss(Row::Match(0, 0, 0));
        assert_eq!(names(&l, Some(row_of(&l, "b/ 1"))), [two(1)]);
        l.dismiss(row_of(&l, "a/ 2"));
        assert_eq!(names(&l, None), [("top".to_owned(), 1)]);
    }

    #[test]
    fn a_file_under_two_folders_is_listed_once_and_settles_in_both() {
        let mut l = ResultList::new(
            vec![("p".into(), "/p".into()), ("q".into(), "/p/q".into())],
            View::List,
        );
        l.add(vec![(0, found("q/f", "x")), (1, found("f", "x"))]);
        let listed = l.listed(None);
        assert_eq!(listed.len(), 1);
        l.settle(&[Settled {
            path: listed[0].path(),
            listed: listed[0].lines.clone(),
            outcomes: vec![LineOutcome::Replaced {
                matches: 1,
                added: 0,
            }],
        }]);
        assert!(l.is_empty());
    }

    #[test]
    fn a_replacement_drops_its_lines_and_moves_the_rest() {
        let mut l = list(&[("f", "x\nx\n\nx\nx"), ("g", "x")], View::List);
        l.select(Row::Match(0, 0, 1));
        let all = l.listed(Some(Row::File(0, 0))).remove(0);
        // Line 0 was dismissed; 1 is replaced by three lines, 3 had changed.
        l.dismiss(Row::Match(0, 0, 0));
        l.settle(&[Settled {
            path: all.path(),
            listed: all.lines[1..3].to_vec(),
            outcomes: vec![
                LineOutcome::Replaced {
                    matches: 1,
                    added: 2,
                },
                LineOutcome::Changed,
            ],
        }]);
        assert_eq!(show(&l), ["p", " f", ">  5", "  6", " g", "  0"]);
        // The last match: the selection goes back to the first.
        l.select(Row::Match(0, 1, 0));
        let g = l.listed(Some(Row::File(0, 1))).remove(0);
        l.settle(&[Settled {
            path: g.path(),
            listed: g.lines,
            outcomes: vec![LineOutcome::Replaced {
                matches: 1,
                added: 0,
            }],
        }]);
        assert_eq!(show(&l), ["p", " f", ">  5", "  6"]);
    }

    /// The files of a listing with the numbers of their lines.
    fn copied(list: &ResultList, row: Option<Row>) -> Vec<String> {
        let listing = list.listing(row, &Request::default(), false);
        let file = |(_, f): &(usize, FileResult)| {
            let lines: Vec<u32> = f.matches.iter().map(|m| m.line).collect();
            format!("{} {lines:?}", f.path.display())
        };
        listing.files.iter().map(file).collect()
    }

    #[test]
    fn a_listing_has_what_is_under_a_row_in_the_order_of_the_view() {
        let mut l = list(FILES, View::List);
        let all = ["a/b/two [0, 2]", "a/one [0]", "top [0]"];
        assert_eq!(copied(&l, None), all);
        // Folded rows are in it too.
        l.collapse_all();
        assert_eq!(copied(&l, None), all);
        l.expand_all();
        assert_eq!(copied(&l, Some(Row::Folder(0))), all);
        assert_eq!(copied(&l, Some(row_of(&l, "a/one"))), ["a/one [0]"]);
        assert_eq!(copied(&l, Some(Row::Match(0, 0, 1))), ["a/b/two [2]"]);
        assert!(l.listing(None, &Request::default(), true).first);
        let one = l.listing(Some(Row::Folder(0)), &Request::default(), true);
        assert!(!one.first, "the count is of the row alone");

        // Directories come before files in the tree.
        let mut l = list(&[("a", "x"), ("b/c", "x"), ("b/d/e", "x")], View::Tree);
        assert_eq!(copied(&l, None), ["b/d/e [0]", "b/c [0]", "a [0]"]);
        let b = row_of(&l, "b/ 2");
        l.toggle(b);
        assert_eq!(copied(&l, Some(b)), ["b/d/e [0]", "b/c [0]"]);
        l.dismiss(b);
        assert_eq!(copied(&l, None), ["a [0]"]);
    }
}
