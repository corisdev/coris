//! Editor groups of the center column (`011-split-view` User Story 4): up to
//! [`MAX_GROUPS`] groups side by side, each with its own tabs and active tab.
//!
//! The first group is the main one. Tabs that may move between groups are
//! listed in the group that holds them; a tab never shown yet is placed in
//! the focused group when it is first shown. Tabs that never move (the
//! caller decides which) belong to the main group without being listed.

use serde::{Deserialize, Serialize};

/// At most this many groups stand side by side.
pub const MAX_GROUPS: usize = 3;
/// The smallest share of the center a group can be dragged down to.
pub const MIN_SHARE: f32 = 0.15;

/// Where a split puts the new group, beside the group it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Down,
}

/// The direction groups stand in: the first split decides it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    #[default]
    Row,
    Column,
}

/// The groups as saved with a workspace's layout (`011` FR-014); each
/// file tab records its own group.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupsLayout {
    pub axis: Axis,
    pub shares: Vec<f32>,
    /// Where the main group stands.
    pub main: usize,
    pub focused: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group<T> {
    /// The main group: never removed, holds the tabs that do not move.
    pub main: bool,
    /// The tabs listed in this group, in order.
    pub tabs: Vec<T>,
    /// The tab the group shows.
    pub active: Option<T>,
    /// Its part of the center along the axis; the shares add up to 1.
    pub share: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Groups<T> {
    groups: Vec<Group<T>>,
    focused: usize,
    axis: Axis,
}

impl<T: Copy + PartialEq> Default for Groups<T> {
    fn default() -> Self {
        Self {
            groups: vec![Group {
                main: true,
                tabs: Vec::new(),
                active: None,
                share: 1.,
            }],
            focused: 0,
            axis: Axis::Row,
        }
    }
}

impl<T: Copy + PartialEq> Groups<T> {
    pub fn groups(&self) -> &[Group<T>] {
        &self.groups
    }

    pub fn len(&self) -> usize {
        self.groups.len()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn axis(&self) -> Axis {
        self.axis
    }

    pub fn focused(&self) -> usize {
        self.focused
    }

    pub fn main(&self) -> usize {
        self.groups.iter().position(|g| g.main).unwrap_or(0)
    }

    /// The group that lists `tab`, else the main group.
    pub fn owner(&self, tab: &T) -> usize {
        self.listed(tab).unwrap_or_else(|| self.main())
    }

    fn listed(&self, tab: &T) -> Option<usize> {
        self.groups.iter().position(|g| g.tabs.contains(tab))
    }

    /// Shows `tab`: its group takes the focus; a tab not listed yet joins
    /// the focused group. Returns the group.
    pub fn show(&mut self, tab: T) -> usize {
        let ix = match self.listed(&tab) {
            Some(ix) => ix,
            None => {
                self.groups[self.focused].tabs.push(tab);
                self.focused
            }
        };
        self.activate(ix, tab);
        ix
    }

    /// Focuses group `ix` showing `tab`, which does not have to be listed.
    pub fn activate(&mut self, ix: usize, tab: T) {
        if let Some(group) = self.groups.get_mut(ix) {
            group.active = Some(tab);
            self.focused = ix;
        }
    }

    /// Focuses group `ix` and returns the tab it shows.
    pub fn focus(&mut self, ix: usize) -> Option<T> {
        let group = self.groups.get(ix)?;
        self.focused = ix;
        group.active
    }

    /// Opens a new group with `tab` on `side` of group `at`. With
    /// [`MAX_GROUPS`] already, the tab moves into group `at` instead.
    /// Returns the group that shows the tab.
    pub fn split(&mut self, tab: T, at: usize, side: Side) -> usize {
        if self.groups.len() >= MAX_GROUPS || at >= self.groups.len() {
            return self.move_to(tab, at.min(self.groups.len() - 1));
        }
        if self.groups.len() == 1 {
            self.axis = if side == Side::Down {
                Axis::Column
            } else {
                Axis::Row
            };
        }
        let half = self.groups[at].share / 2.;
        self.groups[at].share = half;
        let ix = if side == Side::Left { at } else { at + 1 };
        self.groups.insert(
            ix,
            Group {
                main: false,
                tabs: Vec::new(),
                active: None,
                share: half,
            },
        );
        if self.focused >= ix {
            self.focused += 1;
        }
        self.place_only(tab, ix)
    }

    /// Moves `tab` into group `to`, which then shows it.
    pub fn move_to(&mut self, tab: T, to: usize) -> usize {
        self.place_only(tab, to)
    }

    /// The group "Move to Other Group" sends a tab of group `from` to: the
    /// next one, wrapping; `None` when there is only one.
    pub fn other(&self, from: usize) -> Option<usize> {
        (self.groups.len() > 1).then(|| (from + 1) % self.groups.len())
    }

    /// Keeps the tabs `alive` says are; a group left with nothing to show
    /// goes, and its share goes to a neighbour.
    pub fn retain(&mut self, alive: impl Fn(&T) -> bool) {
        for group in &mut self.groups {
            group.tabs.retain(|t| alive(t));
            if group.active.is_some_and(|t| !alive(&t)) {
                group.active = None;
            }
        }
        self.drop_empty();
    }

    /// Sets the border after group `ix` at `at`, a fraction of the center
    /// along the axis; both groups keep at least [`MIN_SHARE`].
    pub fn set_border(&mut self, ix: usize, at: f32) {
        if ix + 1 >= self.groups.len() {
            return;
        }
        let start: f32 = self.groups[..ix].iter().map(|g| g.share).sum();
        let pair = self.groups[ix].share + self.groups[ix + 1].share;
        let first = (at - start).clamp(MIN_SHARE, pair - MIN_SHARE);
        self.groups[ix].share = first;
        self.groups[ix + 1].share = pair - first;
    }

    /// What [`Groups::restore`] needs besides the tabs.
    pub fn layout(&self) -> GroupsLayout {
        GroupsLayout {
            axis: self.axis,
            shares: self.groups.iter().map(|g| g.share).collect(),
            main: self.main(),
            focused: self.focused,
        }
    }

    /// Rebuilds the groups from a saved layout and each tab's saved group,
    /// with whether the group showed it. Groups left empty are dropped.
    pub fn restore(saved: &GroupsLayout, tabs: impl IntoIterator<Item = (T, usize, bool)>) -> Self {
        let count = saved.shares.len().clamp(1, MAX_GROUPS);
        let main = saved.main.min(count - 1);
        let mut groups: Vec<Group<T>> = (0..count)
            .map(|n| Group {
                main: n == main,
                tabs: Vec::new(),
                active: None,
                share: saved.shares.get(n).copied().unwrap_or(1.).max(MIN_SHARE),
            })
            .collect();
        for (tab, n, shown) in tabs {
            let group = &mut groups[n.min(count - 1)];
            group.tabs.push(tab);
            if shown || group.active.is_none() {
                group.active = Some(tab);
            }
        }
        let mut restored = Self {
            groups,
            focused: saved.focused.min(count - 1),
            axis: saved.axis,
        };
        restored.drop_empty();
        restored.normalize();
        restored
    }

    /// Lists `tab` in group `ix` only and shows it there; groups left empty
    /// go. Returns where group `ix` is then.
    fn place_only(&mut self, tab: T, ix: usize) -> usize {
        for (n, group) in self.groups.iter_mut().enumerate() {
            if n == ix {
                if !group.tabs.contains(&tab) {
                    group.tabs.push(tab);
                }
            } else {
                group.tabs.retain(|t| *t != tab);
                if group.active == Some(tab) {
                    group.active = group.tabs.last().copied();
                }
            }
        }
        let ix = ix - self.groups[..ix].iter().filter(|g| Self::empty(g)).count();
        self.drop_empty();
        self.activate(ix, tab);
        ix
    }

    fn empty(group: &Group<T>) -> bool {
        !group.main && group.tabs.is_empty()
    }

    /// Drops groups with no tab left: the share goes to the group before,
    /// else after; the focus stays on the same group, or its neighbour.
    fn drop_empty(&mut self) {
        while let Some(ix) = self.groups.iter().position(Self::empty) {
            if self.groups.len() == 1 {
                break;
            }
            let gone = self.groups.remove(ix);
            let heir = ix.saturating_sub(1).min(self.groups.len() - 1);
            self.groups[heir].share += gone.share;
            if self.focused > ix || (self.focused == ix && ix > 0) {
                self.focused -= 1;
            }
        }
        for group in &mut self.groups {
            if !group.main && !group.active.is_some_and(|t| group.tabs.contains(&t)) {
                group.active = group.tabs.last().copied();
            }
        }
        if self.groups.len() == 1 {
            self.groups[0].share = 1.;
        }
    }

    fn normalize(&mut self) {
        let total: f32 = self.groups.iter().map(|g| g.share).sum();
        if total > 0. {
            for group in &mut self.groups {
                group.share /= total;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(groups: &Groups<u32>) -> Vec<Vec<u32>> {
        groups.groups().iter().map(|g| g.tabs.clone()).collect()
    }

    fn shares(groups: &Groups<u32>) -> Vec<f32> {
        groups.groups().iter().map(|g| g.share).collect()
    }

    #[test]
    fn a_new_tab_joins_the_focused_group() {
        let mut g = Groups::default();
        assert_eq!(g.show(1), 0);
        assert_eq!(g.split(1, 0, Side::Right), 1);
        assert_eq!(g.show(2), 1, "the right group has the focus");
        assert_eq!(tabs(&g), vec![vec![], vec![1, 2]]);
        // A tab never listed is the main group's.
        assert_eq!(g.owner(&9), 0);
        assert_eq!(g.focus(0), None);
        assert_eq!(g.show(3), 0);
        assert_eq!(g.groups()[1].active, Some(2));
    }

    #[test]
    fn splits_go_left_right_or_down_up_to_three() {
        let mut g = Groups::default();
        g.show(1);
        g.show(2);
        g.show(3);
        g.show(4);
        assert_eq!(g.split(2, 0, Side::Down), 1);
        assert_eq!(g.axis(), Axis::Column);
        assert_eq!(shares(&g), vec![0.5, 0.5]);
        assert_eq!(g.split(3, 0, Side::Left), 0);
        assert_eq!(tabs(&g), vec![vec![3], vec![1, 4], vec![2]]);
        assert_eq!(shares(&g), vec![0.25, 0.25, 0.5]);
        assert!(g.groups()[1].main);
        assert_eq!(g.focused(), 0);
        // A fourth would be too many: the tab moves into the group instead.
        assert_eq!(g.split(4, 2, Side::Right), 2);
        assert_eq!(tabs(&g), vec![vec![3], vec![1], vec![2, 4]]);
        assert_eq!(g.groups()[1].active, Some(1));
    }

    #[test]
    fn an_empty_group_goes_and_its_neighbour_takes_its_space() {
        let mut g = Groups::default();
        g.show(1);
        g.show(2);
        g.split(2, 0, Side::Right);
        g.split(1, 0, Side::Right);
        assert_eq!(tabs(&g), vec![vec![], vec![1], vec![2]]);
        // Moving the last tab out removes the group.
        assert_eq!(g.move_to(1, 2), 1);
        assert_eq!(tabs(&g), vec![vec![], vec![2, 1]]);
        assert_eq!(shares(&g), vec![0.5, 0.5]);
        assert_eq!(g.groups()[1].active, Some(1));
        // Closing its tabs removes it too; the main group stays.
        g.retain(|t| *t > 2);
        assert_eq!(tabs(&g), vec![Vec::<u32>::new()]);
        assert_eq!(shares(&g), vec![1.]);
        assert_eq!(g.focused(), 0);
        assert_eq!(g.groups()[0].active, None);
    }

    #[test]
    fn closing_the_active_tab_shows_the_last_one_left() {
        let mut g = Groups::default();
        g.show(1);
        g.split(1, 0, Side::Right);
        g.show(2);
        g.show(3);
        g.show(2);
        g.retain(|t| *t != 2);
        assert_eq!(g.groups()[1].active, Some(3));
        assert_eq!(g.focused(), 1);
    }

    #[test]
    fn the_other_group_wraps_around() {
        let mut g = Groups::default();
        assert_eq!(g.other(0), None);
        g.show(1);
        g.split(1, 0, Side::Right);
        assert_eq!(g.other(0), Some(1));
        assert_eq!(g.other(1), Some(0));
    }

    #[test]
    fn a_border_keeps_both_groups_at_least_the_minimum() {
        let mut g = Groups::default();
        g.show(1);
        g.split(1, 0, Side::Right);
        g.set_border(0, 0.7);
        assert!((g.groups()[0].share - 0.7).abs() < 1e-6);
        g.set_border(0, 0.99);
        assert!((g.groups()[1].share - MIN_SHARE).abs() < 1e-6);
        g.set_border(1, 0.5);
        assert!(
            (g.groups()[1].share - MIN_SHARE).abs() < 1e-6,
            "no border after the last"
        );
    }

    #[test]
    fn a_saved_layout_comes_back_without_its_empty_groups() {
        let mut g = Groups::default();
        g.show(1);
        g.show(2);
        g.show(3);
        g.split(2, 0, Side::Down);
        g.split(3, 0, Side::Left);
        g.show(1);
        let saved = g.layout();
        assert_eq!(saved.main, 1);
        assert_eq!(saved.focused, 1);
        let back = Groups::restore(&saved, [(3, 0, true), (1, 1, true), (2, 2, true)]);
        assert_eq!(back, g);
        // A group whose tabs are all gone is dropped; the main one stays.
        let back = Groups::restore(&saved, [(4, 2, false), (5, 2, true)]);
        assert_eq!(tabs(&back), vec![vec![], vec![4, 5]]);
        assert!(back.groups()[0].main);
        assert_eq!(back.groups()[1].active, Some(5));
        assert_eq!(back.focused(), 0);
    }
}
