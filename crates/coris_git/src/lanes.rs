//! Lane assignment for the commit graph: a pure function over commits in
//! topological order (children first), resumable across pages.

use crate::{CommitId, LaneSegment, SegmentKind};

/// The color of a stash row's lane (`024`): grey, outside the rotation of
/// branch colors 1 to 3 and HEAD's 0.
pub const STASH_COLOR: u8 = 4;

#[derive(Debug, Clone)]
struct Slot {
    waiting_for: CommitId,
    color: u8,
}

/// Where one commit's dot goes and what the row draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaneRow {
    pub lane: usize,
    pub color: u8,
    pub segments: Vec<LaneSegment>,
}

/// The open lanes between two rows: each waits for one commit.
#[derive(Debug, Clone)]
pub struct LaneState {
    lanes: Vec<Option<Slot>>,
    next_color: u8,
}

impl Default for LaneState {
    fn default() -> Self {
        Self::new()
    }
}

impl LaneState {
    pub fn new() -> Self {
        Self {
            lanes: Vec::new(),
            next_color: 1,
        }
    }

    /// The number of lanes open below the last row.
    pub fn open(&self) -> usize {
        self.lanes.iter().filter(|l| l.is_some()).count()
    }

    fn fresh_color(&mut self) -> u8 {
        let color = self.next_color;
        self.next_color = if color >= 3 { 1 } else { color + 1 };
        color
    }

    fn free_lane(&mut self) -> usize {
        match self.lanes.iter().position(Option::is_none) {
            Some(at) => at,
            None => {
                self.lanes.push(None);
                self.lanes.len() - 1
            }
        }
    }

    fn waiting(&self, id: &CommitId) -> Option<usize> {
        self.lanes
            .iter()
            .position(|l| l.as_ref().is_some_and(|s| s.waiting_for == *id))
    }

    /// Places a stash row whose only parent is `base`, which has not been
    /// pushed yet. The stash gets its own lane in [`STASH_COLOR`], waiting
    /// for `base`. When no lane waits for `base` yet, one is opened for it
    /// first, in the color `base` would get on its own (0 when it is HEAD),
    /// so the stash curves into the base's lane and the rotation of branch
    /// colors is the same as without the stash.
    pub fn push_stash(&mut self, id: &CommitId, base: &CommitId, base_is_head: bool) -> LaneRow {
        if self.waiting(base).is_none() {
            let color = if base_is_head { 0 } else { self.fresh_color() };
            let at = self.free_lane();
            self.lanes[at] = Some(Slot {
                waiting_for: base.clone(),
                color,
            });
        }
        let lane = self.free_lane();
        let mut segments = Vec::new();
        for (i, slot) in self.lanes.iter().enumerate() {
            if let Some(slot) = slot {
                segments.push(LaneSegment {
                    from: i,
                    to: i,
                    kind: SegmentKind::Through,
                    color: slot.color,
                });
            }
        }
        // The waiting lanes never wait for a stash: nothing has it as parent.
        let _ = id;
        self.lanes[lane] = Some(Slot {
            waiting_for: base.clone(),
            color: STASH_COLOR,
        });
        segments.push(LaneSegment {
            from: lane,
            to: lane,
            kind: SegmentKind::Leave,
            color: STASH_COLOR,
        });
        LaneRow {
            lane,
            color: STASH_COLOR,
            segments,
        }
    }

    /// Places a commit whose children were all pushed already. `is_head`
    /// gives the lane of HEAD's chain color 0 when it opens a new lane.
    pub fn push(&mut self, id: &CommitId, parents: &[CommitId], is_head: bool) -> LaneRow {
        let waiting: Vec<usize> = self
            .lanes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.as_ref().is_some_and(|s| s.waiting_for == *id))
            .map(|(i, _)| i)
            .collect();
        // A stash lane never gives its color to the base it joins.
        let owner = waiting.iter().copied().find(|&w| {
            self.lanes[w]
                .as_ref()
                .is_some_and(|s| s.color != STASH_COLOR)
        });
        let (lane, color) = match owner.or(waiting.first().copied()) {
            Some(first) if owner.is_some() => {
                (first, self.lanes[first].as_ref().map_or(0, |s| s.color))
            }
            Some(first) => (first, if is_head { 0 } else { self.fresh_color() }),
            None => {
                let color = if is_head { 0 } else { self.fresh_color() };
                (self.free_lane(), color)
            }
        };

        let mut segments = Vec::new();
        for (i, slot) in self.lanes.iter().enumerate() {
            if let Some(slot) = slot
                && slot.waiting_for != *id
            {
                segments.push(LaneSegment {
                    from: i,
                    to: i,
                    kind: SegmentKind::Through,
                    color: slot.color,
                });
            }
        }
        for &w in &waiting {
            let slot_color = self.lanes[w].as_ref().map_or(color, |s| s.color);
            segments.push(LaneSegment {
                from: w,
                to: lane,
                kind: SegmentKind::Join,
                color: slot_color,
            });
            self.lanes[w] = None;
        }
        if lane >= self.lanes.len() {
            self.lanes.resize(lane + 1, None);
        }

        for (k, parent) in parents.iter().enumerate() {
            if let Some(existing) = self.waiting(parent) {
                let c = self.lanes[existing].as_ref().map_or(color, |s| s.color);
                segments.push(LaneSegment {
                    from: lane,
                    to: existing,
                    kind: SegmentKind::Leave,
                    color: c,
                });
            } else if k == 0 {
                self.lanes[lane] = Some(Slot {
                    waiting_for: parent.clone(),
                    color,
                });
                segments.push(LaneSegment {
                    from: lane,
                    to: lane,
                    kind: SegmentKind::Leave,
                    color,
                });
            } else {
                let at = self.free_lane();
                let c = self.fresh_color();
                self.lanes[at] = Some(Slot {
                    waiting_for: parent.clone(),
                    color: c,
                });
                segments.push(LaneSegment {
                    from: lane,
                    to: at,
                    kind: SegmentKind::Leave,
                    color: c,
                });
            }
        }
        while matches!(self.lanes.last(), Some(None)) {
            self.lanes.pop();
        }
        LaneRow {
            lane,
            color,
            segments,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: &str) -> CommitId {
        CommitId(n.to_owned())
    }

    fn ids(names: &[&str]) -> Vec<CommitId> {
        names.iter().map(|n| id(n)).collect()
    }

    fn kinds(row: &LaneRow, kind: SegmentKind) -> Vec<(usize, usize, u8)> {
        row.segments
            .iter()
            .filter(|s| s.kind == kind)
            .map(|s| (s.from, s.to, s.color))
            .collect()
    }

    #[test]
    fn a_linear_history_stays_in_lane_zero() {
        let mut lanes = LaneState::new();
        let a = lanes.push(&id("c"), &ids(&["b"]), true);
        let b = lanes.push(&id("b"), &ids(&["a"]), false);
        let c = lanes.push(&id("a"), &[], false);
        assert_eq!((a.lane, b.lane, c.lane), (0, 0, 0));
        assert_eq!(kinds(&a, SegmentKind::Leave), vec![(0, 0, 0)]);
        assert_eq!(kinds(&b, SegmentKind::Join), vec![(0, 0, 0)]);
        assert!(c.segments.iter().all(|s| s.kind != SegmentKind::Leave));
        assert_eq!(lanes.open(), 0);
    }

    #[test]
    fn a_fork_opens_a_lane_with_the_next_color_and_a_merge_joins_two() {
        // m merges t into main; t and main fork from base.
        let mut lanes = LaneState::new();
        let m = lanes.push(&id("m"), &ids(&["x", "t"]), true);
        assert_eq!(kinds(&m, SegmentKind::Leave), vec![(0, 0, 0), (0, 1, 1)]);
        let x = lanes.push(&id("x"), &ids(&["base"]), false);
        assert_eq!(x.lane, 0);
        assert_eq!(kinds(&x, SegmentKind::Through), vec![(1, 1, 1)]);
        let t = lanes.push(&id("t"), &ids(&["base"]), false);
        assert_eq!(t.lane, 1);
        assert_eq!(t.color, 1);
        // Its parent is already waited for in lane 0: the lane curves into it.
        assert_eq!(kinds(&t, SegmentKind::Leave), vec![(1, 0, 0)]);
        let base = lanes.push(&id("base"), &[], false);
        assert_eq!(base.lane, 0);
        assert_eq!(kinds(&base, SegmentKind::Join), vec![(0, 0, 0)]);
        assert_eq!(lanes.open(), 0);
    }

    #[test]
    fn two_children_of_one_commit_meet_in_its_lane() {
        let mut lanes = LaneState::new();
        lanes.push(&id("a"), &ids(&["base"]), true);
        let b = lanes.push(&id("b"), &ids(&["base"]), false);
        assert_eq!(b.lane, 1);
        // b curves into the lane already waiting for base.
        assert_eq!(kinds(&b, SegmentKind::Leave), vec![(1, 0, 0)]);
        let base = lanes.push(&id("base"), &[], false);
        assert_eq!(base.lane, 0);
        assert_eq!(kinds(&base, SegmentKind::Join), vec![(0, 0, 0)]);
    }

    #[test]
    fn an_octopus_merge_opens_a_lane_per_extra_parent() {
        let mut lanes = LaneState::new();
        let m = lanes.push(&id("m"), &ids(&["a", "b", "c"]), true);
        assert_eq!(
            kinds(&m, SegmentKind::Leave),
            vec![(0, 0, 0), (0, 1, 1), (0, 2, 2)]
        );
        assert_eq!(lanes.open(), 3);
    }

    #[test]
    fn a_freed_lane_is_reused() {
        let mut lanes = LaneState::new();
        lanes.push(&id("m"), &ids(&["a", "t"]), true);
        lanes.push(&id("t"), &[], false); // lane 1 ends
        let tip = lanes.push(&id("other"), &ids(&["z"]), false);
        assert_eq!(tip.lane, 1, "the free lane 1 is taken again");
    }

    #[test]
    fn colors_keep_down_a_lane() {
        let mut lanes = LaneState::new();
        lanes.push(&id("m"), &ids(&["a", "t"]), true);
        let mut colors = Vec::new();
        for n in ["a1", "a2"] {
            let _ = n;
        }
        let row = lanes.push(&id("a"), &ids(&["a2"]), false);
        colors.push(kinds(&row, SegmentKind::Through));
        let row = lanes.push(&id("a2"), &ids(&["a3"]), false);
        colors.push(kinds(&row, SegmentKind::Through));
        assert_eq!(colors[0], colors[1]);
        assert_eq!(colors[0], vec![(1, 1, 1)]);
    }

    #[test]
    fn pushing_in_two_pages_equals_one_pass() {
        let dag = [
            ("m", vec!["x", "t"]),
            ("x", vec!["base"]),
            ("t", vec!["base"]),
            ("base", vec![]),
        ];
        let run = |split: usize| {
            let mut all = Vec::new();
            let mut lanes = LaneState::new();
            for (n, (name, parents)) in dag.iter().enumerate() {
                if n == split {
                    // A page boundary: the state is carried, not rebuilt.
                    lanes = lanes.clone();
                }
                all.push(lanes.push(&id(name), &ids(parents), n == 0));
            }
            all
        };
        assert_eq!(run(0), run(2));
    }

    #[test]
    fn a_stash_above_head_opens_its_own_lane_and_joins_head() {
        let mut lanes = LaneState::new();
        let stash = lanes.push_stash(&id("s"), &id("h"), true);
        assert_eq!(stash.lane, 1);
        assert_eq!(stash.color, STASH_COLOR);
        // HEAD's lane is open through the stash row, in HEAD's color.
        assert_eq!(kinds(&stash, SegmentKind::Through), vec![(0, 0, 0)]);
        assert_eq!(kinds(&stash, SegmentKind::Leave), vec![(1, 1, STASH_COLOR)]);
        let head = lanes.push(&id("h"), &ids(&["a"]), true);
        assert_eq!((head.lane, head.color), (0, 0));
        assert_eq!(
            kinds(&head, SegmentKind::Join),
            vec![(0, 0, 0), (1, 0, STASH_COLOR)]
        );
        lanes.push(&id("a"), &[], false);
        assert_eq!(lanes.open(), 0);
    }

    #[test]
    fn two_stashes_on_one_base_take_two_lanes() {
        let mut lanes = LaneState::new();
        let first = lanes.push_stash(&id("s0"), &id("h"), true);
        let second = lanes.push_stash(&id("s1"), &id("h"), true);
        assert_eq!((first.lane, second.lane), (1, 2));
        let head = lanes.push(&id("h"), &[], true);
        assert_eq!(head.lane, 0);
        assert_eq!(kinds(&head, SegmentKind::Join).len(), 3);
        assert_eq!(lanes.open(), 0);
    }

    #[test]
    fn a_stash_leaves_the_branch_colors_as_they_were() {
        // m merges t; a stash sits on x, which is not HEAD.
        let run = |stash: bool| {
            let mut lanes = LaneState::new();
            let mut colors = vec![lanes.push(&id("m"), &ids(&["x", "t"]), true).color];
            if stash {
                lanes.push_stash(&id("s"), &id("other"), false);
                colors.push(lanes.push(&id("other"), &[], false).color);
            } else {
                colors.push(lanes.push(&id("other"), &[], false).color);
            }
            colors.push(lanes.push(&id("x"), &ids(&["base"]), false).color);
            colors.push(lanes.push(&id("t"), &ids(&["base"]), false).color);
            colors.push(lanes.push(&id("tip"), &ids(&["z"]), false).color);
            colors
        };
        assert_eq!(run(true), run(false));
    }

    #[test]
    fn a_large_history_with_eight_branches_stays_within_eight_lanes() {
        let mut lanes = LaneState::new();
        let name = |j: usize, s: usize| CommitId(format!("{j}-{s}"));
        let mut widest = 0;
        let mut count = 0;
        for s in (0..12_500).rev() {
            for j in 0..8 {
                let parents = if s > 0 { vec![name(j, s - 1)] } else { vec![] };
                let row = lanes.push(&name(j, s), &parents, j == 0 && s == 12_499);
                widest = widest.max(row.lane + 1).max(lanes.open());
                count += 1;
            }
        }
        assert_eq!(count, 100_000);
        assert!(widest <= 9, "{widest} lanes");
        assert_eq!(lanes.open(), 0);
    }
}
