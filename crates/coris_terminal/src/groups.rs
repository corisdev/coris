//! Which terminals show side by side: their order, their widths and who gets
//! the focus after one closes (`specs/071-terminal-links-find-split`, R9).

use crate::TerminalId;

pub const MAX_IN_GROUP: usize = 4;
/// Each side of a split has at least this many columns.
pub const MIN_COLUMNS: u16 = 20;

/// Terminals shown together, from left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    ids: Vec<TerminalId>,
    /// Widths, one for each of `ids`; their sum is 1.
    shares: Vec<f32>,
}

impl Group {
    pub fn ids(&self) -> &[TerminalId] {
        &self.ids
    }

    pub fn shares(&self) -> &[f32] {
        &self.shares
    }
}

/// The groups in the order of the terminal bar. Every open terminal is in one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalGroups {
    groups: Vec<Group>,
}

impl TerminalGroups {
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    fn find(&self, id: TerminalId) -> Option<(usize, usize)> {
        self.groups
            .iter()
            .enumerate()
            .find_map(|(g, group)| Some((g, group.ids.iter().position(|i| *i == id)?)))
    }

    pub fn group_of(&self, id: TerminalId) -> Option<&Group> {
        self.find(id).map(|(g, _)| &self.groups[g])
    }

    /// Adds a group of one at the end.
    pub fn open(&mut self, id: TerminalId) {
        self.groups.push(Group {
            ids: vec![id],
            shares: vec![1.],
        });
    }

    /// Puts the group of `id` before the others.
    pub fn move_first(&mut self, id: TerminalId) {
        if let Some((g, _)) = self.find(id) {
            self.groups[..=g].rotate_right(1);
        }
    }

    /// Whether `source` can be split into halves of `columns_each`.
    pub fn can_split(&self, source: TerminalId, columns_each: u16) -> bool {
        columns_each >= MIN_COLUMNS
            && self
                .group_of(source)
                .is_some_and(|g| g.ids.len() < MAX_IN_GROUP)
    }

    /// Puts `new` to the right of `source`, each with half of its width.
    pub fn split(&mut self, source: TerminalId, new: TerminalId, columns_each: u16) -> bool {
        if !self.can_split(source, columns_each) {
            return false;
        }
        let Some((g, at)) = self.find(source) else {
            return false;
        };
        let group = &mut self.groups[g];
        group.shares[at] /= 2.;
        group.shares.insert(at + 1, group.shares[at]);
        group.ids.insert(at + 1, new);
        true
    }

    /// Removes `id` and gives its width to the others of its group. Returns
    /// who gets the focus if `id` had it: the one to its left, else to its
    /// right, else the last of the group before, else the first left.
    pub fn close(&mut self, id: TerminalId) -> Option<TerminalId> {
        let (g, at) = self.find(id)?;
        let group = &mut self.groups[g];
        group.ids.remove(at);
        group.shares.remove(at);
        if group.ids.is_empty() {
            self.groups.remove(g);
            return match g.checked_sub(1) {
                Some(before) => self.groups[before].ids.last().copied(),
                None => self.groups.first().map(|next| next.ids[0]),
            };
        }
        let sum: f32 = group.shares.iter().sum();
        group.shares.iter_mut().for_each(|s| *s /= sum);
        Some(group.ids[at.saturating_sub(1)])
    }

    /// The next or previous terminal of the group, wrapping; `None` alone.
    pub fn neighbour(&self, id: TerminalId, forward: bool) -> Option<TerminalId> {
        let (g, at) = self.find(id)?;
        let ids = &self.groups[g].ids;
        let step = if forward { 1 } else { ids.len() - 1 };
        (ids.len() > 1).then(|| ids[(at + step) % ids.len()])
    }

    /// Moves the line right of terminal number `divider` of `id`'s group to
    /// `at` (0 to 1 of the group). Neither side gets narrower than `min`, or
    /// than it is when that is less.
    pub fn drag(&mut self, id: TerminalId, divider: usize, at: f32, min: f32) {
        let Some((g, _)) = self.find(id) else { return };
        let shares = &mut self.groups[g].shares;
        if divider + 1 >= shares.len() {
            return;
        }
        let before: f32 = shares[..divider].iter().sum();
        let both = shares[divider] + shares[divider + 1];
        let low = min.min(shares[divider]);
        let high = both - min.min(shares[divider + 1]);
        let left = (at - before).clamp(low, high.max(low));
        shares[divider] = left;
        shares[divider + 1] = both - left;
    }

    /// Gives every terminal of `id`'s group the same width.
    pub fn even(&mut self, id: TerminalId) {
        if let Some((g, _)) = self.find(id) {
            let shares = &mut self.groups[g].shares;
            let each = 1. / shares.len() as f32;
            shares.fill(each);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: TerminalId = TerminalId(1);
    const B: TerminalId = TerminalId(2);
    const C: TerminalId = TerminalId(3);
    const D: TerminalId = TerminalId(4);

    /// One group of `ids`, split one from the other.
    fn group(ids: &[TerminalId]) -> TerminalGroups {
        let mut g = TerminalGroups::default();
        g.open(ids[0]);
        for pair in ids.windows(2) {
            assert!(g.split(pair[0], pair[1], 40));
        }
        g
    }

    fn shares(g: &TerminalGroups) -> &[f32] {
        g.groups()[0].shares()
    }

    fn close_to(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn a_split_halves_its_source_and_stands_beside_it() {
        let mut g = group(&[A, B]);
        assert!(g.split(A, C, 20));
        assert_eq!(g.groups()[0].ids(), [A, C, B]);
        assert_eq!(shares(&g), [0.25, 0.25, 0.5]);
    }

    #[test]
    fn four_terminals_and_twenty_columns_are_the_limits() {
        let mut g = group(&[A, B, C, D]);
        assert!(!g.can_split(A, 40));
        assert!(!g.split(A, TerminalId(5), 40));
        assert_eq!(g.groups()[0].ids().len(), 4);
        let g = group(&[A]);
        assert!(g.can_split(A, 20));
        assert!(!g.can_split(A, 19));
        assert!(!g.can_split(B, 40), "not open");
    }

    #[test]
    fn a_close_gives_width_and_focus_to_the_others() {
        let mut g = group(&[A, B, C]);
        assert_eq!(g.close(B), Some(A), "the one to the left");
        assert!(close_to(shares(&g), &[2. / 3., 1. / 3.]));
        assert_eq!(g.close(A), Some(C), "else the one to the right");
        assert_eq!(shares(&g), [1.]);
        assert_eq!(g.close(C), None);
        assert!(g.groups().is_empty());
        assert_eq!(g.close(C), None);
    }

    #[test]
    fn the_last_of_a_group_hands_over_to_the_group_before() {
        let mut g = group(&[A, B]);
        g.open(C);
        g.open(D);
        assert_eq!(g.close(C), Some(B));
        assert_eq!(g.close(D), Some(B));
        g.open(C);
        g.close(A);
        assert_eq!(g.close(B), Some(C), "the first has none before it");
        g.open(A);
        g.open(B);
        g.move_first(A);
        let order: Vec<TerminalId> = g.groups().iter().flat_map(|g| g.ids().to_vec()).collect();
        assert_eq!(order, [A, C, B]);
    }

    #[test]
    fn a_divider_moves_width_between_its_two_sides_only() {
        let mut g = group(&[A, B, C]);
        g.drag(A, 0, 0.6, 0.1);
        assert!(close_to(shares(&g), &[0.6, 0.15, 0.25]));
        g.drag(C, 1, 0.99, 0.1);
        assert!(close_to(shares(&g), &[0.6, 0.3, 0.1]));
        g.drag(A, 0, 0., 0.2);
        assert!(close_to(shares(&g), &[0.2, 0.7, 0.1]));
        // Already narrower than the least width: it does not jump.
        g.drag(A, 1, 0.95, 0.2);
        assert!(close_to(shares(&g), &[0.2, 0.7, 0.1]));
        g.drag(A, 2, 0.5, 0.1);
        assert!(close_to(shares(&g), &[0.2, 0.7, 0.1]), "no such divider");
        g.even(B);
        assert!(close_to(shares(&g), &[1. / 3.; 3]));
    }

    #[test]
    fn the_neighbour_wraps_inside_the_group() {
        let mut g = group(&[A, B, C]);
        g.open(D);
        assert_eq!(g.neighbour(C, true), Some(A));
        assert_eq!(g.neighbour(A, false), Some(C));
        assert_eq!(g.neighbour(B, true), Some(C));
        assert_eq!(g.neighbour(D, true), None);
    }
}
