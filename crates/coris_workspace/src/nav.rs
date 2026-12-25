//! Go Back and Go Forward (`specs/008-command-palette`, research R17): the
//! places a window has shown, in order, and where the user is among them.
//!
//! A place is an editor tab with its caret line, a session's Chat tab, or a
//! diff or results tab.
//! Only jumps the app makes are recorded; the caller decides which.

use std::path::PathBuf;

/// The most places kept; the oldest go first.
pub const NAV_LIMIT: usize = 50;
/// A jump of more than this many lines in one file is a new place, as in
/// VS Code; a shorter one only moves the current place's line.
pub const NAV_JUMP_LINES: u32 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// `path` is absolute; `line` starts at 0, as the editor's caret line.
    File {
        path: PathBuf,
        line: u32,
    },
    Session(String),
    /// A diff tab, by its number, that a file was opened from (`078`).
    Diff(usize),
    /// A results tab, by its number (`080`).
    Results(usize),
}

/// The places behind and ahead of the one being shown.
#[derive(Debug, Default)]
pub struct History {
    places: Vec<Place>,
    /// The index of the place being shown, if any.
    at: Option<usize>,
}

impl History {
    /// The user arrived at `place`. Places ahead are dropped, as a browser
    /// does on a new link.
    pub fn visit(&mut self, place: Place) {
        if self.current() == Some(&place) {
            return;
        }
        if let (
            Some(Place::File { path, line }),
            Place::File {
                path: new,
                line: to,
            },
        ) = (self.current_mut(), &place)
            && path == new
            && line.abs_diff(*to) <= NAV_JUMP_LINES
        {
            *line = *to;
            return;
        }
        let keep = self.at.map_or(0, |at| at + 1);
        self.places.truncate(keep);
        self.places.push(place);
        if self.places.len() > NAV_LIMIT {
            self.places.remove(0);
        }
        self.at = Some(self.places.len() - 1);
    }

    /// The caret of the place being shown moved to `line`, so Back returns
    /// to where the caret was. Does nothing for a session.
    pub fn set_line(&mut self, line: u32) {
        if let Some(Place::File { line: current, .. }) = self.current_mut() {
            *current = line;
        }
    }

    /// The previous place that `is_live` accepts, which becomes the current
    /// one. `None`, with nothing moved, when there is none.
    pub fn back(&mut self, is_live: impl Fn(&Place) -> bool) -> Option<Place> {
        let at = self.at?;
        let found = (0..at).rev().find(|&i| is_live(&self.places[i]))?;
        self.at = Some(found);
        Some(self.places[found].clone())
    }

    /// The next place that `is_live` accepts.
    pub fn forward(&mut self, is_live: impl Fn(&Place) -> bool) -> Option<Place> {
        let at = self.at?;
        let found = (at + 1..self.places.len()).find(|&i| is_live(&self.places[i]))?;
        self.at = Some(found);
        Some(self.places[found].clone())
    }

    /// There is a place behind the current one, live or not.
    pub fn can_back(&self) -> bool {
        self.at.is_some_and(|at| at > 0)
    }

    /// There is a place ahead of the current one, live or not.
    pub fn can_forward(&self) -> bool {
        self.at.is_some_and(|at| at + 1 < self.places.len())
    }

    pub fn clear(&mut self) {
        self.places.clear();
        self.at = None;
    }

    /// The place being shown.
    pub fn current(&self) -> Option<&Place> {
        self.places.get(self.at?)
    }

    fn current_mut(&mut self) -> Option<&mut Place> {
        let at = self.at?;
        self.places.get_mut(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, line: u32) -> Place {
        Place::File {
            path: format!("/w/{name}").into(),
            line,
        }
    }

    fn session(id: &str) -> Place {
        Place::Session(id.into())
    }

    fn live(_: &Place) -> bool {
        true
    }

    #[test]
    fn visits_go_back_and_forward() {
        let mut h = History::default();
        assert!(!h.can_back() && !h.can_forward());
        h.visit(file("a", 0));
        h.visit(session("s"));
        h.visit(file("b", 5));
        assert!(h.can_back() && !h.can_forward());
        assert_eq!(h.back(live), Some(session("s")));
        assert_eq!(h.back(live), Some(file("a", 0)));
        assert!(!h.can_back() && h.can_forward());
        assert_eq!(h.forward(live), Some(session("s")));
        assert_eq!(h.forward(live), Some(file("b", 5)));
        assert_eq!(h.forward(live), None);
    }

    /// A closed results tab is passed over (`080`).
    #[test]
    fn a_results_tab_is_a_place_while_it_is_open() {
        let mut h = History::default();
        h.visit(file("a", 0));
        h.visit(Place::Results(1));
        h.visit(Place::Results(2));
        h.visit(file("b", 0));
        assert_eq!(h.back(|p| *p != Place::Results(2)), Some(Place::Results(1)));
        assert_eq!(h.back(live), Some(file("a", 0)));
    }

    #[test]
    fn a_visit_after_going_back_drops_the_places_ahead() {
        let mut h = History::default();
        h.visit(file("a", 0));
        h.visit(file("b", 0));
        h.visit(file("c", 0));
        h.back(live);
        h.back(live);
        h.visit(file("d", 0));
        assert!(!h.can_forward());
        assert_eq!(h.back(live), Some(file("a", 0)));
        assert_eq!(h.forward(live), Some(file("d", 0)));
    }

    #[test]
    fn ten_lines_in_one_file_move_the_line_and_eleven_make_a_place() {
        let mut h = History::default();
        h.visit(file("a", 100));
        h.visit(file("a", 110));
        assert!(!h.can_back());
        h.visit(file("a", 121));
        assert!(h.can_back());
        assert_eq!(h.back(live), Some(file("a", 110)));
    }

    #[test]
    fn a_session_makes_a_place_unless_it_is_the_current_one() {
        let mut h = History::default();
        h.visit(session("s"));
        h.visit(session("s"));
        assert!(!h.can_back());
        h.visit(session("t"));
        h.visit(session("s"));
        assert!(h.can_back());
        assert_eq!(h.current(), Some(&session("s")));
    }

    #[test]
    fn the_oldest_place_goes_past_the_limit() {
        let mut h = History::default();
        for i in 0..NAV_LIMIT + 5 {
            h.visit(file(&format!("f{i}"), 0));
        }
        let mut steps = 0;
        let mut last = None;
        while let Some(p) = h.back(live) {
            steps += 1;
            last = Some(p);
        }
        assert_eq!(steps, NAV_LIMIT - 1);
        assert_eq!(last, Some(file("f5", 0)));
    }

    #[test]
    fn set_line_moves_the_current_file_place_only() {
        let mut h = History::default();
        h.set_line(3); // nothing to move
        h.visit(file("a", 0));
        h.set_line(40);
        h.visit(file("b", 0));
        assert_eq!(h.back(live), Some(file("a", 40)));
        h.visit(session("s"));
        h.set_line(9);
        assert_eq!(h.back(live), Some(file("a", 40)));
    }

    #[test]
    fn places_that_are_not_live_are_skipped() {
        let mut h = History::default();
        h.visit(file("a", 0));
        h.visit(file("gone", 0));
        h.visit(file("b", 0));
        let alive = |p: &Place| p != &file("gone", 0);
        assert_eq!(h.back(alive), Some(file("a", 0)));
        assert_eq!(h.forward(alive), Some(file("b", 0)));
        // Nothing live behind: nothing moves.
        h.back(alive);
        assert_eq!(h.back(alive), None);
        assert_eq!(h.forward(alive), Some(file("b", 0)));
        let none = |_: &Place| false;
        assert_eq!(h.back(none), None);
        assert!(h.can_back());
    }

    #[test]
    fn clear_forgets_everything() {
        let mut h = History::default();
        h.visit(file("a", 0));
        h.visit(file("b", 0));
        h.clear();
        assert!(!h.can_back() && !h.can_forward());
        assert_eq!(h.back(live), None);
        h.visit(file("c", 0));
        assert!(!h.can_back());
    }
}
