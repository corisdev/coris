//! The findings of a session's code reviews (`087`): their states, where
//! their lines are now, and what the user does with them. The rules are
//! `coris_agent::findings`'; the card is `review_card`, the marks in a diff
//! are `diff_comments`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use coris_agent::findings::{self, Now, Place, State, ToFix};
use coris_agent::now_millis;
use coris_agent::{CodeReview, Entry, Finding, FindingRef, Findings, SendState, SessionId};
use coris_git::{DiffSide, Repository};
use gpui_kit::{App, Context, FocusHandle, Task};

use super::{AgentSessions, SessionView};
use crate::Shell;
use crate::diff_view::DiffId;

/// The places are worked out this long after an edit.
pub(crate) const EDIT_REST: Duration = Duration::from_millis(100);

/// Where a finding stands now, and the Changes diff that shows its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spot {
    pub now: Now,
    pub side: Option<DiffSide>,
}

impl Spot {
    /// As the agent said, until it is worked out.
    fn unknown(finding: &Finding) -> Self {
        Self {
            now: Now {
                place: finding.line.map_or(Place::NoLine, |_| Place::Same),
                changed: false,
            },
            side: None,
        }
    }

    /// The line it stands at, if it can be followed.
    pub fn line(&self, finding: &Finding) -> Option<u32> {
        match self.now.place {
            Place::Same => finding.line,
            Place::Moved { line } => Some(line),
            _ => None,
        }
    }

    /// It points somewhere.
    pub fn stands(&self) -> bool {
        matches!(
            self.now.place,
            Place::Same | Place::Moved { .. } | Place::NoLine
        )
    }
}

/// What the card of one review shows.
#[derive(Debug, Clone, Default)]
pub(crate) struct CardView {
    pub ticked: BTreeSet<u32>,
    pub open: BTreeSet<u32>,
    /// The rows over the first ones show.
    pub all: bool,
    /// An older card the user opened.
    pub unfolded: bool,
    /// The row the keys act on.
    pub current: Option<u32>,
}

/// "Walk Through": the finding it is at, and the diff that shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Walk {
    pub at: FindingRef,
    pub tab: DiffId,
}

/// What states rest on besides the review itself.
#[derive(Clone, PartialEq)]
struct RestsOn {
    findings: Findings,
    waiting: Vec<FindingRef>,
    changes: u64,
    live: Option<u32>,
}

/// The states of a review as last worked out.
struct Known {
    on: RestsOn,
    states: Rc<Vec<State>>,
}

/// The window's part of a session's reviews; never saved.
#[derive(Default)]
pub struct ReviewViews {
    cards: HashMap<String, CardView>,
    focus: RefCell<HashMap<String, FocusHandle>>,
    states: RefCell<HashMap<String, Known>>,
    spots: HashMap<FindingRef, Spot>,
    /// Marks in a diff the user opened or folded, against their default.
    pub(crate) marks: HashMap<FindingRef, bool>,
    pub(crate) walk: Option<Walk>,
    /// The turn that runs and the findings its messages brought.
    fixing: Option<(u32, Vec<FindingRef>)>,
    /// The findings of a queued message taken back into the message box.
    pub(crate) edited: Vec<ToFix>,
    /// The queue row "Show" points at, for a moment.
    pub(crate) shown_row: Option<u32>,
    /// The keys moved to a row: it is brought into view.
    pub(crate) reveal: Rc<Cell<bool>>,
    /// The card is narrower than its buttons need in one row.
    pub(crate) narrow: bool,
    /// The places are being worked out, or were.
    following: Option<Task<()>>,
}

impl ReviewViews {
    /// The places were never worked out.
    pub(crate) fn wants_places(&self) -> bool {
        self.following.is_none()
    }

    pub(crate) fn card(&self, call: &str) -> CardView {
        self.cards.get(call).cloned().unwrap_or_default()
    }

    pub(crate) fn focus(&self, call: &str, cx: &App) -> FocusHandle {
        self.focus
            .borrow_mut()
            .entry(call.to_owned())
            .or_insert_with(|| cx.focus_handle().tab_stop(true).tab_index(0))
            .clone()
    }

    pub(crate) fn spot(&self, reference: &FindingRef, finding: &Finding) -> Spot {
        let known = self.spots.get(reference).copied();
        known.unwrap_or_else(|| Spot::unknown(finding))
    }
}

impl SessionView {
    /// The cards in the transcript, with their entries.
    pub(crate) fn reviews(&self) -> impl DoubleEndedIterator<Item = (usize, &CodeReview)> {
        let entries = self.conversation.entries().iter().enumerate();
        entries.filter_map(|(ix, e)| match e {
            Entry::CodeReview(review) => Some((ix, &**review)),
            _ => None,
        })
    }

    pub(crate) fn code_review(&self, call: &str) -> Option<(usize, &CodeReview)> {
        self.reviews().find(|(_, r)| r.call == call)
    }

    pub(crate) fn finding(&self, at: &FindingRef) -> Option<(&CodeReview, &Finding)> {
        let (_, review) = self.code_review(&at.review)?;
        Some((review, review.finding(at.finding)?))
    }

    /// The findings of messages that did not go out yet.
    fn waiting_findings(&self) -> Vec<FindingRef> {
        let mut waiting = self.info.queue.findings();
        let held = self.setup.iter().flat_map(|s| &s.held);
        waiting.extend(held.flat_map(|m| &m.findings).map(|f| f.finding.clone()));
        waiting.extend(self.sending_findings());
        waiting.extend(self.review_views.edited.iter().map(|f| f.finding.clone()));
        if let Some((_, fixing)) = &self.review_views.fixing {
            waiting.retain(|w| !fixing.contains(w));
        }
        waiting
    }

    /// The findings of the message that is being sent.
    fn sending_findings(&self) -> Vec<FindingRef> {
        let mut entries = self.conversation.entries().iter().rev();
        let sending = entries.find_map(|e| match e {
            Entry::User {
                message,
                state: SendState::Sending,
                ..
            } => Some(&message.findings),
            _ => None,
        });
        let sending = sending.into_iter().flatten();
        sending.map(|f| f.finding.clone()).collect()
    }

    /// Without the turns a restored checkpoint cut away.
    pub(crate) fn findings_left(&self) -> Findings {
        let entries = self.conversation.entries().iter();
        self.findings.without_cut(entries.filter_map(|e| match e {
            Entry::Restore(restore) => Some(&**restore),
            _ => None,
        }))
    }

    /// The states of `review`'s findings, worked out again only when
    /// something they rest on changed.
    pub(crate) fn finding_states(&self, review: &CodeReview) -> Rc<Vec<State>> {
        let live = self.info.state.is_live_turn().then_some(self.turn);
        let now = RestsOn {
            findings: self.findings_left(),
            waiting: self.waiting_findings(),
            changes: self.review.revision(),
            live,
        };
        let mut known = self.review_views.states.borrow_mut();
        if let Some(known) = known.get(&review.call).filter(|k| k.on == now) {
            return known.states.clone();
        }
        let states = Rc::new(findings::states(
            review,
            &now.findings,
            &now.waiting,
            &self.review,
            live,
        ));
        let new = Known {
            on: now,
            states: states.clone(),
        };
        known.insert(review.call.clone(), new);
        states
    }

    /// Entries that hold a review changed.
    pub(super) fn reviews_changed(&mut self) {
        self.review_views.states.borrow_mut().clear();
    }

    /// `turn` began: the findings of the message that started it.
    pub(super) fn begin_fix(&mut self, turn: u32) {
        let refs = self.sending_findings();
        self.review_views.fixing = Some((turn, refs.clone()));
        self.findings.begin(turn, now_millis(), refs);
    }

    /// A message that joined the running turn.
    pub(super) fn steer_fix(&mut self, refs: Vec<FindingRef>) {
        if let Some((_, fixing)) = &mut self.review_views.fixing {
            fixing.extend(refs.clone());
        }
        self.findings.begin(self.turn, now_millis(), refs);
    }

    /// The message of the turn did not go out.
    pub(super) fn unsent_fix(&mut self) {
        if let Some((turn, refs)) = self.review_views.fixing.take() {
            self.findings.unsent(turn, &refs);
        }
    }

    pub(super) fn end_fix(&mut self, turn: u32, differs: Vec<PathBuf>, last: String) {
        self.review_views.fixing = None;
        self.findings.end(turn, differs, last);
    }

    /// The findings of `review` a walk goes through, in the card's order.
    pub(crate) fn walk_of(&self, review: &CodeReview) -> Vec<u32> {
        let states = self.finding_states(review);
        findings::walk(review, &states, |id| self.in_diff(review, id))
    }

    fn in_diff(&self, review: &CodeReview, id: u32) -> bool {
        review.finding(id).is_some_and(|f| {
            let spot = self.review_views.spot(&review.reference(f), f);
            spot.side.is_some() && spot.stands()
        })
    }

    /// Those not dismissed that a walk leaves out.
    pub(crate) fn walk_leaves_out(&self, review: &CodeReview) -> usize {
        let states = self.finding_states(review);
        let of_all = states.iter().filter(|s| **s != State::Dismissed).count();
        of_all - self.walk_of(review).len()
    }

    /// The finding after or before the walk's in the card's order, also when
    /// the one it is at was dismissed.
    pub(crate) fn walk_step(&self, forward: bool) -> Option<FindingRef> {
        let at = &self.review_views.walk.as_ref()?.at;
        let (_, review) = self.code_review(&at.review)?;
        let walk = self.walk_of(review);
        let order: Vec<u32> = review.findings.iter().map(|f| f.id).collect();
        let here = order.iter().position(|id| *id == at.finding)?;
        let next = match forward {
            true => order[here + 1..].iter().find(|id| walk.contains(id)),
            false => order[..here].iter().rev().find(|id| walk.contains(id)),
        }?;
        Some(FindingRef {
            review: at.review.clone(),
            finding: *next,
        })
    }
}

impl AgentSessions {
    /// Changes what the card of review `call` shows.
    pub(crate) fn change_card(
        &mut self,
        id: &SessionId,
        call: &str,
        change: impl FnOnce(&mut CardView),
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.session_mut(id)
            && let Some((ix, _)) = s.code_review(call)
        {
            change(s.review_views.cards.entry(call.to_owned()).or_default());
            s.list.remeasure_items(ix..ix + 1);
            cx.notify();
        }
    }

    /// Asks the agent to fix those of `ids` that can be sent, in one message
    /// of the user's.
    pub(crate) fn fix_findings(
        &mut self,
        id: &SessionId,
        call: &str,
        ids: &[u32],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(s) = self.session(id) else {
            return Err("no such session".into());
        };
        let Some((_, review)) = s.code_review(call) else {
            return Ok(());
        };
        let states = s.finding_states(review);
        let chosen: Vec<(&CodeReview, &Finding, Now)> = review
            .findings
            .iter()
            .zip(states.iter())
            .filter(|(f, _)| ids.contains(&f.id))
            .map(|(f, state)| (f, state, s.review_views.spot(&review.reference(f), f).now))
            .filter(|(_, state, now)| can_fix(state, now))
            .map(|(f, _, now)| (review, f, now))
            .collect();
        if chosen.is_empty() {
            return Ok(());
        }
        let sent: Vec<u32> = chosen.iter().map(|(_, f, _)| f.id).collect();
        let message = findings::message(&chosen);
        self.send_message(id, message, false, cx)?;
        self.change_card(id, call, |c| c.ticked.retain(|t| !sent.contains(t)), cx);
        self.mark_dirty(id);
        Ok(())
    }

    pub(crate) fn dismiss_findings(
        &mut self,
        id: &SessionId,
        call: &str,
        ids: &[u32],
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session_mut(id) else {
            return;
        };
        let Some((_, review)) = s.code_review(call) else {
            return;
        };
        let states = s.finding_states(review);
        let refs: Vec<FindingRef> = review
            .findings
            .iter()
            .zip(states.iter())
            .filter(|(f, state)| ids.contains(&f.id) && state.can_dismiss())
            .map(|(f, _)| review.reference(f))
            .collect();
        s.findings.dismiss(&refs);
        self.change_card(
            id,
            call,
            |c| {
                for one in &refs {
                    c.ticked.remove(&one.finding);
                    c.open.remove(&one.finding);
                }
            },
            cx,
        );
        self.mark_dirty(id);
    }

    /// Brings finding `only` of review `call` back, or the one dismissed
    /// last.
    pub(crate) fn undo_dismiss(
        &mut self,
        id: &SessionId,
        call: &str,
        only: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let Some(s) = self.session_mut(id) else {
            return;
        };
        let one = match only {
            Some(finding) => Some(FindingRef {
                review: call.to_owned(),
                finding,
            }),
            None => s.findings.last_dismissed(call).cloned(),
        };
        let Some(one) = one else { return };
        if s.findings.undo_dismiss(Some(&one)).is_some() {
            self.change_card(id, call, |c| c.current = Some(one.finding), cx);
            self.mark_dirty(id);
        }
    }

    /// Ends the walks that are in diff `tab`; whether there were any.
    pub(crate) fn end_walks_in(&mut self, tab: DiffId) -> bool {
        let mut ended = false;
        for s in &mut self.sessions {
            let walk = &mut s.review_views.walk;
            ended |= walk.take_if(|w| w.tab == tab).is_some();
        }
        ended
    }

    fn set_spots(
        &mut self,
        id: &SessionId,
        spots: HashMap<FindingRef, Spot>,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.session_mut(id)
            && s.review_views.spots != spots
        {
            s.review_views.spots = spots;
            cx.notify();
        }
    }
}

/// It can go to the agent: its file is there, and nothing is under way.
pub(crate) fn can_fix(state: &State, now: &Now) -> bool {
    state.can_fix() && now.place != Place::FileGone
}

/// The repository whose Changes diffs show a session's findings, with its
/// root as the findings' paths have it.
type Changes = Option<(Arc<dyn Repository>, PathBuf)>;

/// Where each of `list` stands: `texts` are those of open editors, which
/// come before the disk's.
fn spots(
    list: &[(FindingRef, Finding)],
    mut texts: HashMap<PathBuf, Option<String>>,
    changes: Changes,
) -> HashMap<FindingRef, Spot> {
    let mut diffs: HashMap<PathBuf, Vec<(DiffSide, coris_git::FileDiff)>> = HashMap::new();
    let mut found = HashMap::new();
    for (reference, finding) in list {
        let Some(path) = &finding.path else {
            found.insert(reference.clone(), Spot::unknown(finding));
            continue;
        };
        let text = texts
            .entry(path.clone())
            .or_insert_with(|| std::fs::read_to_string(path).ok());
        let mut spot = Spot {
            now: findings::place(finding, text.as_deref()),
            side: None,
        };
        if spot.stands()
            && let Some((repo, root)) = &changes
        {
            let sides = diffs
                .entry(path.clone())
                .or_insert_with(|| changes_of(repo.as_ref(), root, path));
            let line = spot.line(finding);
            let shows = |diff: &coris_git::FileDiff| match line {
                None => !diff.hunks.is_empty(),
                Some(line) => shows_line(diff, finding, line),
            };
            spot.side = sides.iter().find(|(_, d)| shows(d)).map(|(side, _)| *side);
        }
        found.insert(reference.clone(), spot);
    }
    found
}

/// The diffs whose new side is the file as it is now: the staged one only
/// while nothing is changed on top of it.
fn changes_of(
    repo: &dyn Repository,
    root: &Path,
    path: &Path,
) -> Vec<(DiffSide, coris_git::FileDiff)> {
    let Ok(path) = path.strip_prefix(root) else {
        return Vec::new();
    };
    let sides = [DiffSide::Unstaged, DiffSide::Staged].into_iter();
    sides
        .filter_map(|side| Some((side, repo.diff(path, side).ok()?)))
        .find(|(_, diff)| !diff.hunks.is_empty())
        .into_iter()
        .collect()
}

/// `diff` has `line` on its new side, and it is the finding's.
pub(crate) fn shows_line(diff: &coris_git::FileDiff, finding: &Finding, line: u32) -> bool {
    let mut lines = diff.hunks.iter().flat_map(|h| &h.lines);
    lines.any(|l| l.new_no == Some(line) && is_line_of(&l.text, finding))
}

/// The text of a line is the one the finding was made for, as far as known.
fn is_line_of(text: &str, finding: &Finding) -> bool {
    let anchor = finding.anchor.as_ref();
    anchor.is_none_or(|a| a.line.trim_end() == text.trim_end())
}

impl Shell {
    /// Works out again where the findings of session `id` are, `after` a
    /// while, off this thread.
    pub(crate) fn follow_findings(
        &mut self,
        id: &SessionId,
        after: Duration,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else { return };
        let list: Vec<(FindingRef, Finding)> = s
            .reviews()
            .flat_map(|(_, r)| r.findings.iter().map(|f| (r.reference(f), f.clone())))
            .collect();
        if list.is_empty() {
            return;
        }
        let editors = self.editors.read(cx);
        let mut texts = HashMap::new();
        for path in list.iter().filter_map(|(_, f)| f.path.as_ref()) {
            let doc = editors.find(path).filter(|d| editors.is_modified(*d));
            if let Some(text) = doc.and_then(|d| editors.text(d, cx)) {
                texts.insert(path.clone(), Some(text));
            }
        }
        let git = self.git.read(cx);
        let mut blocks = git.repos.iter();
        let changes = blocks
            .find(|b| agents.owner_of(&b.root).as_ref() == Some(id))
            .map(|b| {
                let root = std::fs::canonicalize(&b.root).unwrap_or_else(|_| b.root.clone());
                (b.repo.clone(), root)
            });
        let session = id.clone();
        let agents = self.agents.downgrade();
        let task = cx.spawn(async move |_, cx| {
            if !after.is_zero() {
                cx.background_executor().timer(after).await;
            }
            let work = cx
                .background_executor()
                .spawn(async move { spots(&list, texts, changes) });
            let found = work.await;
            agents
                .update(cx, |a, cx| a.set_spots(&session, found, cx))
                .ok();
        });
        self.agents.update(cx, |a, _| {
            if let Some(s) = a.session_mut(id) {
                // One at a time: the newest knows best.
                s.review_views.following = Some(task);
            }
        });
    }

    /// The session shows: its places are worked out, unless they were.
    pub(crate) fn follow_findings_once(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let s = self.agents.read(cx).session(id);
        if s.is_some_and(|s| s.review_views.following.is_none()) {
            self.follow_findings(id, Duration::ZERO, cx);
        }
    }

    /// Files changed: the sessions with findings in one of those that
    /// `touched` names follow them.
    pub(crate) fn findings_touched(
        &mut self,
        touched: impl Fn(&Path) -> bool,
        after: Duration,
        cx: &mut Context<Self>,
    ) {
        let sessions = self.agents.read(cx).sessions().iter();
        let ids: Vec<SessionId> = sessions
            .filter(|s| {
                let mut findings = s.reviews().flat_map(|(_, r)| &r.findings);
                findings.any(|f| f.path.as_deref().is_some_and(&touched))
            })
            .map(|s| s.info.id.clone())
            .collect();
        for id in ids {
            self.follow_findings(&id, after, cx);
        }
    }

    /// The text of an open editor changed, or was saved.
    pub(crate) fn findings_edited(&mut self, id: crate::editor::DocId, cx: &mut Context<Self>) {
        let doc = self.editors.read(cx).doc(id);
        if let Some(key) = doc.map(|d| d.key.clone()) {
            self.findings_touched(|path| path == key, EDIT_REST, cx);
        }
    }
}
