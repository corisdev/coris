//! Following the agent (`030` User Story 1): which tool calls move the
//! editor, to which line, and how often. Only what the agent already
//! reports in its tool calls is used (FR-005).
//!
//! The on/off flag is [`crate::SessionInfo::follow`], saved with the
//! session; [`Follow`] is the in-memory state of one session.

use std::path::{Component, PathBuf};
use std::time::{Duration, Instant};

use coris_git::{LineKind, diff_texts};

use crate::{ToolCall, ToolKind};

/// The editor moves at most once per step and always ends on the latest
/// place (edge case "faster than the eye can follow").
pub const FOLLOW_STEP: Duration = Duration::from_millis(250);

/// A place the agent reported: the file, its 1-based line and what the
/// agent does there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowTarget {
    pub path: PathBuf,
    pub line: u32,
    pub verb: &'static str,
}

/// The place a tool call reads or edits inside one of `roots`, the folders
/// the session works in, or `None` for calls that do neither (commands,
/// searches) or point elsewhere.
pub fn target(call: &ToolCall, roots: &[PathBuf]) -> Option<FollowTarget> {
    if !matches!(
        call.kind,
        ToolKind::Read | ToolKind::Edit | ToolKind::Create | ToolKind::Delete
    ) {
        return None;
    }
    let path = call
        .locations
        .first()
        .or_else(|| call.diffs.first().map(|d| &d.path))?;
    let inside = path.is_absolute()
        && roots.iter().any(|root| path.starts_with(root))
        && !path.components().any(|c| c == Component::ParentDir);
    if !inside {
        return None;
    }
    let from_diff = || {
        let diff = call.diffs.iter().find(|d| &d.path == path)?;
        let changed = diff_texts(path, diff.old_text.as_deref(), Some(&diff.new_text));
        let line = changed
            .hunks
            .first()?
            .lines
            .iter()
            .find(|l| l.kind != LineKind::Context)?;
        line.new_no.or(line.old_no)
    };
    Some(FollowTarget {
        path: path.clone(),
        line: call.line.or_else(from_diff).unwrap_or(1).max(1),
        verb: call.kind.verb_ing(),
    })
}

/// One session's following while a turn runs.
#[derive(Debug, Clone, Default)]
pub struct Follow {
    paused: bool,
    latest: Option<FollowTarget>,
    shown: Option<FollowTarget>,
    last_move: Option<Instant>,
}

impl Follow {
    /// The agent's latest place.
    pub fn report(&mut self, target: FollowTarget) {
        self.latest = Some(target);
    }

    /// The place to show now, if the editor should move: a new place, not
    /// paused, and the last move at least [`FOLLOW_STEP`] ago.
    pub fn due(&mut self, now: Instant) -> Option<FollowTarget> {
        if self.paused || self.latest == self.shown {
            return None;
        }
        if self
            .last_move
            .is_some_and(|last| now.saturating_duration_since(last) < FOLLOW_STEP)
        {
            return None;
        }
        self.last_move = Some(now);
        self.shown = self.latest.clone();
        self.shown.clone()
    }

    /// A place is waiting for the next step.
    pub fn waiting(&self) -> bool {
        !self.paused && self.latest != self.shown
    }

    /// The user scrolled, clicked or typed in the followed editor.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Resumes and returns the latest place to show at once.
    pub fn resume(&mut self, now: Instant) -> Option<FollowTarget> {
        self.paused = false;
        self.last_move = Some(now);
        self.shown = self.latest.clone();
        self.shown.clone()
    }

    /// The turn ended: the bar and the mark go; the on/off flag stays.
    pub fn end_turn(&mut self) {
        *self = Follow::default();
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// What the editor shows, for the bar and the line mark.
    pub fn shown(&self) -> Option<&FollowTarget> {
        self.shown.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ProposedDiff, ToolStatus};

    fn call(kind: ToolKind, path: &str, line: Option<u32>) -> ToolCall {
        ToolCall {
            id: "t".into(),
            kind,
            title: String::new(),
            status: ToolStatus::Running,
            locations: vec![path.into()],
            line,
            command: None,
            output: Vec::new(),
            diffs: Vec::new(),
            added: 0,
            removed: 0,
            started_at: 0,
            ended_at: None,
            subagent: None,
            parent: None,
            mcp: None,
            pictures: vec![],
        }
    }

    fn w() -> &'static [PathBuf] {
        static ROOTS: std::sync::OnceLock<[PathBuf; 2]> = std::sync::OnceLock::new();
        ROOTS.get_or_init(|| ["/w".into(), "/added".into()])
    }

    #[test]
    fn reads_and_edits_inside_the_working_directory_are_followed() {
        let read = target(&call(ToolKind::Read, "/w/src/a.rs", Some(10)), w()).unwrap();
        assert_eq!(
            read,
            FollowTarget {
                path: "/w/src/a.rs".into(),
                line: 10,
                verb: "Reading"
            }
        );
        for kind in [ToolKind::Edit, ToolKind::Create, ToolKind::Delete] {
            assert!(
                target(&call(kind, "/w/a.rs", None), w()).is_some(),
                "{kind:?}"
            );
        }
        for kind in [
            ToolKind::Run,
            ToolKind::Search,
            ToolKind::Fetch,
            ToolKind::Other,
        ] {
            assert!(
                target(&call(kind, "/w/a.rs", None), w()).is_none(),
                "{kind:?}"
            );
        }
        assert!(target(&call(ToolKind::Read, "/added/a.rs", None), w()).is_some());
        assert!(target(&call(ToolKind::Read, "/elsewhere/a.rs", None), w()).is_none());
        assert!(target(&call(ToolKind::Read, "/w/../etc/passwd", None), w()).is_none());
        assert!(target(&call(ToolKind::Read, "a.rs", None), w()).is_none());
        let mut none = call(ToolKind::Read, "/w/a.rs", None);
        none.locations.clear();
        assert!(target(&none, w()).is_none());
    }

    #[test]
    fn the_line_comes_from_the_location_else_the_diff_else_the_top() {
        let mut edit = call(ToolKind::Edit, "/w/b.rs", None);
        assert_eq!(target(&edit, w()).unwrap().line, 1);
        edit.diffs.push(ProposedDiff {
            path: "/w/b.rs".into(),
            old_text: Some("1\n2\n3\n4\n5\n".into()),
            new_text: "1\n2\n3\nfour\n5\n".into(),
        });
        assert_eq!(target(&edit, w()).unwrap().line, 4);
        edit.line = Some(2);
        assert_eq!(target(&edit, w()).unwrap().line, 2);
        // Only a diff, no location.
        edit.locations.clear();
        edit.line = None;
        assert_eq!(target(&edit, w()).unwrap().path, PathBuf::from("/w/b.rs"));
    }

    fn at(line: u32) -> FollowTarget {
        FollowTarget {
            path: "/w/a.rs".into(),
            line,
            verb: "Reading",
        }
    }

    #[test]
    fn the_editor_moves_once_per_step_and_ends_on_the_latest() {
        let t0 = Instant::now();
        let mut f = Follow::default();
        assert_eq!(f.due(t0), None);
        f.report(at(1));
        assert_eq!(f.due(t0), Some(at(1)));
        assert_eq!(f.due(t0), None, "nothing new");
        f.report(at(2));
        f.report(at(3));
        assert!(f.waiting());
        assert_eq!(f.due(t0 + Duration::from_millis(100)), None);
        assert_eq!(f.due(t0 + FOLLOW_STEP), Some(at(3)));
        assert!(!f.waiting());
        assert_eq!(f.shown(), Some(&at(3)));
    }

    #[test]
    fn pause_holds_the_editor_and_resume_jumps_to_the_latest() {
        let t0 = Instant::now();
        let mut f = Follow::default();
        f.report(at(1));
        f.due(t0);
        f.pause();
        f.report(at(9));
        assert!(f.paused());
        assert!(!f.waiting());
        assert_eq!(f.due(t0 + FOLLOW_STEP * 4), None);
        assert_eq!(f.resume(t0 + FOLLOW_STEP * 4), Some(at(9)));
        assert!(!f.paused());
        f.end_turn();
        assert_eq!((f.shown(), f.paused()), (None, false));
    }
}
