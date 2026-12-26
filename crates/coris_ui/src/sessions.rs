//! Sessions sidebar: agent sessions grouped under their workspace folder
//! (`003`, `027` contracts/ui.md).

use std::path::PathBuf;

use coris_agent::split::{Part, PartState};
use coris_agent::{RunMode, SessionId, SessionInfo, SessionState, SessionWorkdir};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, ElementId, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, anchored, deferred, div,
};

use crate::Shell;
use crate::agent_sessions::elapsed;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot, heading, worktree_icon};
use gpui_kit::component::tooltip::Tooltip;

/// The hover group of a session row, for its close button.
const ROW_GROUP: &str = "session-row";

/// The workspace folders, by name and root.
pub(crate) fn roots(shell: &Shell) -> Vec<(String, PathBuf)> {
    shell
        .workspace
        .projects
        .iter()
        .map(|p| (p.name.clone(), p.root.clone()))
        .collect()
}

/// The sidebar's order: each workspace folder's sessions, newest first, then
/// an "Other" group for sessions outside them; a fork follows its parent
/// (`064` US4.8). The split (`011`) follows it.
pub(crate) fn groups<'a, T>(
    roots: &[(String, PathBuf)],
    items: impl Iterator<Item = &'a T> + Clone,
    info: impl Fn(&T) -> &SessionInfo,
) -> Vec<(String, Vec<&'a T>)> {
    let newest_first = |mut v: Vec<&'a T>| {
        v.sort_by_key(|t| std::cmp::Reverse(info(t).created_at));
        let listed = |id: &SessionId| v.iter().any(|t| info(t).id == *id);
        let (top, forks): (Vec<&'a T>, Vec<&'a T>) = v
            .iter()
            .partition(|t| info(t).parent.as_ref().is_none_or(|p| !listed(p)));
        let mut out = Vec::with_capacity(v.len());
        let mut stack: Vec<&'a T> = top.into_iter().rev().collect();
        while let Some(t) = stack.pop() {
            out.push(t);
            let id = &info(t).id;
            stack.extend(
                forks
                    .iter()
                    .rev()
                    .filter(|f| info(f).parent.as_ref() == Some(id))
                    .copied(),
            );
        }
        // A cycle of parents cannot happen, but nothing is ever dropped.
        for t in &v {
            if !out.iter().any(|o| info(o).id == info(t).id) {
                out.push(t);
            }
        }
        // The attempts of one task sit together, A to D, where the first of
        // them falls (`066` US1.5).
        let mut grouped: Vec<&'a T> = Vec::with_capacity(out.len());
        for t in out {
            match &info(t).attempt {
                None => grouped.push(t),
                Some(a) => {
                    let seen = grouped
                        .iter()
                        .any(|g| info(g).attempt.as_ref().is_some_and(|b| b.group == a.group));
                    if !seen {
                        let mut same: Vec<&'a T> = v
                            .iter()
                            .filter(|o| {
                                info(o).attempt.as_ref().is_some_and(|b| b.group == a.group)
                            })
                            .copied()
                            .collect();
                        same.sort_by_key(|o| info(o).attempt.as_ref().map(|b| b.letter));
                        grouped.extend(same);
                    }
                }
            }
        }
        grouped
    };
    let mut groups: Vec<(String, Vec<&'a T>)> = roots
        .iter()
        .map(|(name, root)| {
            let inside = items.clone().filter(|t| info(t).folder == *root).collect();
            (name.clone(), newest_first(inside))
        })
        .collect();
    let other: Vec<&'a T> = items
        .filter(|t| !roots.iter().any(|(_, r)| *r == info(t).folder))
        .collect();
    if !other.is_empty() {
        groups.push(("Other".into(), newest_first(other)));
    }
    groups
}

/// The key a group is folded under: its folder root, "" for "Other".
pub(crate) fn group_key(roots: &[(String, PathBuf)], index: usize) -> String {
    roots
        .get(index)
        .map(|(_, root)| root.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What a row shows, read before the listeners borrow the context.
struct Row {
    info: SessionInfo,
    pending: usize,
    /// Its pull request needs the user (`074`).
    pull_waits: bool,
    /// A message waits for the user's answer about what its folder brings
    /// (`091`).
    review: bool,
    /// "1 hook, 1 server": what the user declined and it works without.
    without: Option<String>,
    /// The oldest request that waits is a question, not a permission.
    asks: bool,
    /// It is about a plan (`069`).
    plan: bool,
    running_since: Option<std::time::Instant>,
    /// Text of another session waits in its message box (`089`).
    handed: bool,
    /// How many sub-agents the session started, and those that run or wait
    /// (`049` US5).
    subagents: usize,
    live: Vec<crate::subagents::Subagent>,
    /// Background tasks that run (`073`).
    tasks: usize,
    /// A fork listed under its parent: indented (`064` US4.8).
    fork: bool,
    /// An idle attempt's state in the design's words: "Done · 4m", or its
    /// failed tests in red (`066` US1.5).
    attempt_note: Option<(String, bool)>,
    /// What became of the tests after its last turn (`082`).
    tests_note: Option<(String, coris_agent::Tone)>,
    /// For the session that proposed a split (`090`): how its parts stand.
    parts: Vec<PartState>,
    /// For a part: whose, how it stands and how long it worked.
    part: Option<(SessionId, PartState, String)>,
}

/// A split is folded as a folder is, under its session's own key.
fn split_key(lead: &SessionId) -> String {
    format!("split:{}", lead.0)
}

/// The time the turns of `entries` took: "4m".
fn working_time(entries: &[coris_agent::Entry]) -> String {
    let secs = coris_agent::attempts::working_secs(entries);
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

/// An idle attempt's state: its last test run when tests failed, else
/// "Done · <working time>" once a turn has ended.
fn attempt_note(
    shell: &Shell,
    session: &crate::agent_sessions::SessionView,
) -> Option<(String, bool)> {
    session.info.attempt.as_ref()?;
    if session.info.state != SessionState::Idle {
        return None;
    }
    let entries = session.conversation.entries();
    if let SessionWorkdir::Worktree { worktree, .. } = &session.info.workdir {
        match shell.last_test(entries, worktree).map(|(_, r)| r) {
            Some(Ok(counts)) if counts.failed > 0 => {
                let n = counts.failed;
                return Some((
                    format!("{n} test{} failed", if n == 1 { "" } else { "s" }),
                    true,
                ));
            }
            Some(Err(false)) => return Some(("Tests failed".into(), true)),
            _ => {}
        }
    }
    entries
        .iter()
        .any(|e| matches!(e, coris_agent::Entry::TurnEnd { .. }))
        .then(|| {
            let time = working_time(entries);
            (format!("Done \u{b7} {time}"), false)
        })
}

/// The oldest request that waits is about a plan the user can read.
fn plan_waits(s: &crate::agent_sessions::SessionView) -> bool {
    let plan = s.conversation.waiting_plan();
    let plan = plan.and_then(|(_, p)| p.request.as_ref()).map(|r| r.id);
    plan.is_some() && s.pending_request().map(|r| r.id) == plan
}

pub fn render(shell: &Shell, cx: &mut Context<Shell>) -> impl IntoElement {
    let (all, selected_id): (Vec<Row>, Option<SessionId>) = {
        let agents = shell.agents.read(cx);
        (
            agents
                .sessions()
                .iter()
                .filter(|s| !s.info.closed)
                .map(|s| Row {
                    info: s.info.clone(),
                    pending: s.conversation.pending_permissions()
                        + s.conversation.pending_questions()
                        + usize::from(agents.waiting_call(&s.info.id).is_some()),
                    pull_waits: s.pull_waits,
                    review: s.waits_for_review(),
                    without: (s.brought()).filter(|b| !b.asks).map(|b| b.counts.clone()),
                    asks: match (s.pending_request(), s.pending_question()) {
                        (Some(p), Some(q)) => q.id < p.id,
                        (None, Some(_)) => true,
                        _ => false,
                    },
                    plan: plan_waits(s),
                    running_since: s.running_since,
                    handed: s.handed,
                    fork: s.info.parent.as_ref().is_some_and(|p| {
                        agents.sessions().iter().any(|o| {
                            o.info.id == *p && !o.info.closed && o.info.folder == s.info.folder
                        })
                    }),
                    attempt_note: attempt_note(shell, s),
                    tests_note: shell.tests_note(s, cx),
                    parts: agents.parts_of(&s.info.id),
                    part: agents.lead_of(&s.info.id).and_then(|lead| {
                        let split = agents.session(&lead)?.info.split.as_ref()?;
                        let state = agents.parts_of(&lead).remove(split.part_of(&s.info.id)?);
                        let time = working_time(s.conversation.entries());
                        Some((lead, state, time))
                    }),
                    subagents: s.conversation.subagents().len(),
                    tasks: s.tasks.running_count(),
                    live: s
                        .conversation
                        .running_subagents()
                        .into_iter()
                        .filter_map(|c| crate::subagents::Subagent::of(c, &s.conversation, false))
                        .collect(),
                })
                .collect(),
            agents.selected_id().cloned(),
        )
    };
    let mut list = div()
        .id("session-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_2))
        .px(size(theme::SPACE_6));
    let roots = roots(shell);
    // Sessions marked as done wait in the Done group, after every folder
    // group (`027` FR-028).
    let (done, all): (Vec<Row>, Vec<Row>) = all.into_iter().partition(|r| r.info.done);
    let groups = groups(&roots, all.iter(), |row| &row.info);
    let mono = Fonts::mono(cx);
    // The draft's folder, its second line, and whether it is on screen.
    let draft = shell.draft.as_ref().map(|d| {
        let d = d.read(cx);
        (d.folder_root().cloned(), d.row_detail())
    });
    let draft_shown = shell.draft_shown(cx);
    let keys: Vec<String> = (0..groups.len()).map(|i| group_key(&roots, i)).collect();
    let fold_all = fold_all_button(shell, keys, cx);
    let mut rows: Vec<AnyElement> = Vec::new();
    for (index, (name, sessions)) in groups.iter().enumerate() {
        let key = group_key(&roots, index);
        let folded = shell.collapsed_sessions.contains(&key);
        let root = roots.get(index).map(|(_, root)| root.clone());
        rows.push(
            div()
                .when_first(index == 0)
                .id(ElementId::Name(format!("session-group-{index}").into()))
                .group(FOLDER_GROUP)
                .h(theme::height(theme::ROW_HEIGHT))
                .pl(size(theme::SPACE_6))
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_6))
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::ELEVATED)))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .child(div().text_color(color(theme::MUTED)).child(if folded {
                    "\u{25b8}"
                } else {
                    "\u{25be}"
                }))
                .child(div().min_w_0().truncate().child(name.clone()))
                .when(folded && !sessions.is_empty(), |b| {
                    b.child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(color(theme::MUTED))
                            .child(sessions.len().to_string()),
                    )
                })
                .when_some(root.clone(), |header, root| {
                    // Its own "+": the draft with this folder (US1b.2).
                    header.child(div().flex_1()).child(
                        div()
                            .id(ElementId::Name(format!("session-group-new-{index}").into()))
                            .size(size(theme::SESSIONS_ICON_BUTTON))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_ICON_BUTTON))
                            .cursor_pointer()
                            .invisible()
                            .group_hover(FOLDER_GROUP, |s| s.visible())
                            .hover(|b| b.bg(color(theme::BORDER_STRONG)))
                            .child(codicon(Codicon::Add, theme::ICON_SIZE_SMALL, theme::MUTED))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_draft(Some(root.clone()), window, cx)
                            }))
                            .test_support(),
                    )
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if !this.collapsed_sessions.remove(&key) {
                        this.collapsed_sessions.insert(key.clone());
                    }
                    this.save_layout(cx);
                    cx.notify();
                }))
                .test_support()
                .into_any_element(),
        );
        if let Some((Some(draft_root), detail)) = &draft
            && root.as_ref() == Some(draft_root)
        {
            rows.push(draft_row(detail.clone(), draft_shown, cx));
        }
        let has_draft = draft
            .as_ref()
            .is_some_and(|(r, _)| r.is_some() && r.as_ref() == root.as_ref());
        if sessions.is_empty() && !folded && !has_draft {
            rows.push(
                div()
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_4))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child("No sessions. Start one to work in this folder.")
                    .into_any_element(),
            );
        }
        let shown = |session: &Row| {
            let selected = selected_id.as_ref() == Some(&session.info.id);
            // A folded group still shows the selected session and those
            // waiting for an answer.
            let waits = session.pending > 0 || session.pull_waits || session.review;
            let hidden = folded && !selected && !waits;
            (!hidden, selected)
        };
        // A part stands under the session that proposed it (`090`).
        let under = |session: &&&Row| {
            let lead = session.part.as_ref().map(|(lead, ..)| lead);
            lead.is_some_and(|lead| sessions.iter().any(|s| s.info.id == *lead))
        };
        for session in sessions.iter().filter(|s| !under(s)) {
            let (show, selected) = shown(session);
            let parts = part_rows(session, sessions);
            if !parts.is_empty() {
                let split_folded =
                    (shell.collapsed_sessions).contains(&split_key(&session.info.id));
                if show {
                    rows.push(session_row(
                        session,
                        selected,
                        Some(split_folded),
                        &mono,
                        cx,
                    ));
                }
                for part in parts {
                    match part {
                        PartRow::Session(part) => {
                            let (show, selected) = shown(part);
                            if show && (selected || !split_folded) {
                                rows.push(session_row(part, selected, None, &mono, cx));
                            }
                        }
                        PartRow::NotStarted(ix, part, reason) if !folded && !split_folded => {
                            let lead = &session.info.id;
                            rows.push(not_started_row(lead, ix, part, reason, cx));
                        }
                        PartRow::NotStarted(..) => {}
                    }
                }
                continue;
            }
            if !show {
                continue;
            }
            if let Some(attempt) = &session.info.attempt
                && !rows_attempt_group_started(sessions, session, attempt)
            {
                rows.push(attempt_group_row(attempt, sessions, cx));
            }
            rows.push(session_row(session, selected, None, &mono, cx));
            // After a group's last attempt, those that did not start.
            if let Some(attempt) = &session.info.attempt {
                let next_same = sessions
                    .iter()
                    .skip_while(|s| s.info.id != session.info.id)
                    .nth(1)
                    .is_some_and(|s| {
                        s.info
                            .attempt
                            .as_ref()
                            .is_some_and(|a| a.group == attempt.group)
                    });
                if !next_same {
                    for failed in shell
                        .failed_attempts
                        .iter()
                        .filter(|f| f.group == attempt.group)
                    {
                        rows.push(failed_attempt_row(failed, &mono, cx));
                    }
                }
            }
        }
    }
    if !done.is_empty() {
        rows.push(done_header(shell.done_open, done.len(), cx));
    }
    if shell.done_open {
        let mut done = done;
        done.sort_by_key(|r| std::cmp::Reverse(r.info.created_at));
        for session in &done {
            let selected = selected_id.as_ref() == Some(&session.info.id);
            rows.push(done_row(session, &roots, selected, cx));
        }
    }
    list = list.children(rows);

    div()
        .id("sessions")
        .relative()
        .w(size(shell.sessions_width))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(color(theme::PANEL))
        .border_r_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .relative()
                .h(theme::height(theme::TAB_BAR_HEIGHT))
                .flex_shrink_0()
                .pl(size(theme::SPACE_12))
                .pr(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_2))
                .child(heading("SESSIONS"))
                .children(header_counts(shell, cx))
                .child(div().flex_1())
                .child(fold_all)
                .child(crate::history::button(shell, cx))
                .child(
                    div()
                        .id("new-session")
                        .size(size(theme::SESSIONS_ICON_BUTTON))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(size(theme::RADIUS_ICON_BUTTON))
                        .cursor_pointer()
                        .hover(|b| b.bg(color(theme::ELEVATED)))
                        .child(codicon(Codicon::Add, theme::ICON_SIZE, theme::MUTED))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_new_session(window, cx)
                        }))
                        .test_support(),
                )
                .children(crate::history::popover_anchor(shell, cx)),
        )
        .child(list)
        .child(crate::agent_usage::section(shell, cx))
        .child(crate::panels::handle(crate::panels::Side::Sessions, cx))
        .children(crate::panels::width_label(
            shell,
            crate::panels::Side::Sessions,
            cx,
        ))
        .test_support()
}

/// Collapse All while any folder group is open, else Expand All. A
/// collapsed group still shows its selected and waiting sessions.
fn fold_all_button(shell: &Shell, keys: Vec<String>, cx: &mut Context<Shell>) -> AnyElement {
    let any_open = keys.iter().any(|k| !shell.collapsed_sessions.contains(k));
    let (id, label, glyph) = if any_open {
        ("sessions-collapse", "Collapse All", Codicon::CollapseAll)
    } else {
        ("sessions-expand", "Expand All", Codicon::ExpandAll)
    };
    div()
        .id(id)
        .size(size(theme::SESSIONS_ICON_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .child(codicon(glyph, theme::ICON_SIZE_SMALL, theme::MUTED))
        .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            for key in &keys {
                if any_open {
                    this.collapsed_sessions.insert(key.clone());
                } else {
                    this.collapsed_sessions.remove(key);
                }
            }
            this.save_layout(cx);
            cx.notify();
        }))
        .test_support()
        .into_any_element()
}

/// After "SESSIONS": the running count and the "N needs you" pill, each
/// hidden at zero (`027` US9, `Main.dc.html` @ `dae88b2`).
fn header_counts(shell: &Shell, cx: &mut Context<Shell>) -> Vec<AnyElement> {
    let agents = shell.agents.read(cx);
    let running: Vec<String> = agents
        .running_titles()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let waiting = agents.waiting().len();
    // Who waits and why: "Fix tests: 2 questions", "Docs: approval".
    let reasons: Vec<String> = agents
        .waiting()
        .into_iter()
        .filter_map(|id| agents.session(id))
        .map(|s| {
            let questions = s.conversation.pending_questions();
            let approval = if plan_waits(s) { "a plan" } else { "approval" };
            let asked = s.conversation.pending_permissions() + questions;
            let call = agents.waiting_call(&s.info.id).is_some();
            let why = match (questions, s.conversation.pending_permissions()) {
                _ if s.waits_for_review() && asked == 0 && !call => {
                    "what its folder brings".to_owned()
                }
                _ if s.pull_waits && asked == 0 && !call => "its pull request".to_owned(),
                (0, _) => approval.to_owned(),
                (1, 0) => "a question".to_owned(),
                (n, 0) => format!("{n} questions"),
                (n, _) => format!(
                    "{approval} and {n} question{}",
                    if n == 1 { "" } else { "s" }
                ),
            };
            format!("{}: {why}", s.info.title)
        })
        .collect();
    let mut out = Vec::new();
    if !running.is_empty() {
        let tip = format!(
            "{} {} running: {}",
            running.len(),
            if running.len() == 1 {
                "session"
            } else {
                "sessions"
            },
            running.join(", ")
        );
        out.push(
            div()
                .id("sessions-running")
                .ml(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND))
                .child(dot(theme::AGENT, theme::DOT_SIZE))
                .child(running.len().to_string())
                .aria_label(tip.clone())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .test_support()
                .into_any_element(),
        );
    }
    if waiting > 0 {
        let key = coris_workspace::palette::binding_label(crate::agent_sessions::NEXT_WAITING_KEY);
        let tip = if waiting == 1 {
            format!(
                "1 session needs you: go to it ({key}) \u{b7} {}",
                reasons.join("; ")
            )
        } else {
            format!(
                "{waiting} sessions need you: go to the next ({key}) \u{b7} {}",
                reasons.join("; ")
            )
        };
        out.push(
            div()
                .id("sessions-needs-you")
                .ml(size(theme::SPACE_6))
                .h(theme::room(theme::NEEDS_YOU_HEIGHT, theme::TEXT_XS))
                .px(size(theme::SPACE_6))
                .flex()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(color(theme::APPROVAL_BORDER))
                .text_size(theme::text(theme::TEXT_XS))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::AGENT))
                .cursor_pointer()
                .child(format!("{waiting} needs you"))
                .aria_label(tip.clone())
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.select_next_waiting(window, cx)
                }))
                .test_support()
                .into_any_element(),
        );
    }
    out
}

/// Folder headers after the first sit 8 px lower.
trait FirstGroup {
    fn when_first(self, first: bool) -> Self;
}

impl FirstGroup for Div {
    fn when_first(self, first: bool) -> Self {
        if first {
            self
        } else {
            self.mt(size(theme::SPACE_8))
        }
    }
}

impl Row {
    fn indented(&self) -> bool {
        self.fork || self.info.attempt.is_some() || self.part.is_some()
    }
}

fn row_id(prefix: &str, id: &SessionId) -> ElementId {
    ElementId::Name(format!("{prefix}-{}", id.0).into())
}

/// What stands under a split's session: its parts that have a session here,
/// and those that did not start.
enum PartRow<'a> {
    Session(&'a Row),
    NotStarted(usize, &'a Part, &'a str),
}

fn part_rows<'a>(lead: &'a Row, sessions: &[&'a Row]) -> Vec<PartRow<'a>> {
    let parts = lead.info.split.iter().flat_map(|s| s.parts.iter());
    parts
        .enumerate()
        .filter_map(|(ix, part)| match (&part.session, &part.not_started) {
            (Some(id), _) => {
                let row = sessions.iter().find(|s| s.info.id == *id);
                row.map(|row| PartRow::Session(row))
            }
            (None, Some(reason)) => Some(PartRow::NotStarted(ix, part, reason)),
            (None, None) => None,
        })
        .collect()
}

/// "Refund button", "Not started: <reason>", "Try Again" (`090` US1.9).
fn not_started_row(
    lead: &SessionId,
    ix: usize,
    part: &Part,
    reason: &str,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let text = format!("Not started: {reason}");
    let lead = lead.clone();
    div()
        .ml(size(theme::SPACE_16))
        .py(size(theme::SPACE_8))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(part.title.clone()),
                )
                .child(
                    div()
                        .id(ElementId::Name(format!("split-reason-{}", ix + 1).into()))
                        .aria_label(text.clone())
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .tooltip({
                            let text = text.clone();
                            move |window, cx| Tooltip::new(text.clone()).build(window, cx)
                        })
                        .child(text)
                        .test_support(),
                ),
        )
        .child(
            crate::chat::link(
                ElementId::Name(format!("split-try-{}", ix + 1).into()),
                "Try Again",
            )
            .role(gpui_kit::Role::Button)
            .aria_label(format!("Try Again: {}", part.title))
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.try_part_again(&lead, ix, window, cx)
            }))
            .test_support(),
        )
        .into_any_element()
}

/// `split_folded` when its parts stand under it (`090`).
fn session_row(
    session: &Row,
    selected: bool,
    split_folded: Option<bool>,
    mono: &gpui_kit::SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = session.info.id.clone();
    let menu_id = id.clone();
    let drag = crate::split::DraggedSession {
        id: id.clone(),
        title: session.info.title.clone().into(),
    };
    let mut card = crate::chat::draggable(div().id(row_id("session", &id)), drag)
        .group(ROW_GROUP)
        .relative()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .pt(size(theme::SPACE_8))
        .pb(size(theme::SPACE_8))
        .when(session.indented(), |card| card.ml(size(theme::SPACE_16)))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .cursor_pointer()
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.select_session(&id, window, cx);
            this.focus_question(&id, window, cx);
        }))
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                this.toggle_session_menu(&menu_id, event.position, cx)
            }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .when(
                    !session.info.connected && !session.info.state.is_ended(),
                    |row| {
                        // The agent's process is stopped; it reconnects on demand.
                        row.child(
                            div()
                                .id(row_id("session-disconnected", &session.info.id))
                                .size(size(theme::DOT_SIZE))
                                .flex_shrink_0()
                                .rounded_full()
                                .border_1()
                                .border_color(color(theme::MUTED))
                                .test_support(),
                        )
                    },
                )
                .children(split_folded.map(|folded| {
                    let key = split_key(&session.info.id);
                    div()
                        .id(row_id("split-fold", &session.info.id))
                        .role(gpui_kit::Role::Button)
                        .aria_label(if folded {
                            "Show the parts"
                        } else {
                            "Hide the parts"
                        })
                        .flex_shrink_0()
                        .text_color(color(theme::MUTED))
                        .child(if folded { "\u{25b8}" } else { "\u{25be}" })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if !this.collapsed_sessions.remove(&key) {
                                this.collapsed_sessions.insert(key.clone());
                            }
                            this.save_layout(cx);
                            cx.notify();
                        }))
                        .test_support()
                }))
                .when(session.fork, |row| {
                    row.child(codicon(
                        Codicon::RepoForked,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(match &session.info.attempt {
                            // "A · Claude Code" (`066` US1.5).
                            Some(a) => format!("{} \u{b7} {}", a.letter, session.info.agent_name),
                            None => session.info.title.clone(),
                        }),
                )
                .children(tasks(session))
                .children(session.handed.then(|| {
                    // Text of another session waits in its message box (`089`).
                    div()
                        .id(row_id("session-handed", &session.info.id))
                        .flex_shrink_0()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Draft")
                        .test_support()
                }))
                .child(match split_folded {
                    Some(_) => lead_state(session),
                    None => state(session),
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(detail(session, split_folded, mono).flex_1().min_w_0())
                .children(crate::github::chip::in_row(&session.info, cx)),
        )
        // The selected session lists its running sub-agents; a click scrolls
        // the chat to one (`049` US5).
        .when(selected, |card| {
            card.children(session.live.iter().enumerate().map(|(n, agent)| {
                let (sid, child) = (session.info.id.clone(), agent.id.clone());
                div()
                    .id(row_id(&format!("session-subagent-{n}"), &session.info.id))
                    .h(theme::room(
                        theme::SESSIONS_SUBAGENT_ROW,
                        theme::SUBAGENT_RETURNED_TEXT,
                    ))
                    .pl(size(theme::SESSIONS_SUBAGENT_INDENT - theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_7))
                    .cursor_pointer()
                    .text_size(theme::text(theme::SUBAGENT_RETURNED_TEXT))
                    .text_color(color(theme::FOREGROUND))
                    .child(crate::subagents::state_icon(agent.state))
                    .child(div().min_w_0().truncate().child(agent.line()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.select_session(&sid, window, cx);
                        this.agents
                            .update(cx, |a, cx| a.reveal_call(&sid, &child, cx));
                    }))
                    .test_support()
            }))
        })
        .when(!session.info.state.is_live_turn(), |card| {
            let id = session.info.id.clone();
            card.child(
                div()
                    .id(row_id("session-close", &session.info.id))
                    .absolute()
                    .top(size(theme::SPACE_6))
                    .right(size(theme::SPACE_6))
                    .size(size(theme::SESSIONS_ICON_BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(size(theme::RADIUS_ICON_BUTTON))
                    .bg(color(theme::ELEVATED))
                    .cursor_pointer()
                    .invisible()
                    .group_hover(ROW_GROUP, |s| s.visible())
                    .hover(|s| s.bg(color(theme::BORDER_STRONG)))
                    .child(codicon(
                        Codicon::Close,
                        theme::ICON_SIZE_SMALL,
                        theme::MUTED,
                    ))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.close_session(&id, window, cx);
                    }))
                    .test_support(),
            )
        })
        .test_support();
    if selected {
        card = card.bg(color(theme::SELECTED)).child(
            // The design's inset 2 px agent-colored edge.
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(size(theme::INDICATOR_THICKNESS))
                .rounded_l(size(theme::RADIUS_BUTTON))
                .bg(color(theme::AGENT)),
        );
    }
    card.into_any_element()
}

/// An attempt that did not start: "<letter> · <agent>", Failed, and why,
/// with × to dismiss it (`066` US1.6).
fn failed_attempt_row(
    failed: &crate::compare_view::FailedAttempt,
    mono: &gpui_kit::SharedString,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let key = format!("{}-{}", failed.group, failed.letter);
    let (group, letter) = (failed.group.clone(), failed.letter);
    div()
        .id(ElementId::Name(format!("attempt-failed-{key}").into()))
        .relative()
        .ml(size(theme::SPACE_16))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .py(size(theme::SPACE_8))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(format!("{} \u{b7} {}", failed.letter, failed.agent)),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::DANGER))
                        .child("Failed"),
                ),
        )
        .child(
            div()
                .flex()
                .gap(size(theme::SPACE_4))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .child(failed.branch.clone()),
                )
                .child("\u{b7}")
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("attempt-failed-reason-{key}").into(),
                        ))
                        .min_w_0()
                        .truncate()
                        .text_color(color(theme::DANGER))
                        .aria_label(failed.reason.clone())
                        .child(failed.reason.clone())
                        .test_support(),
                ),
        )
        .child(
            div()
                .id(ElementId::Name(
                    format!("attempt-failed-close-{key}").into(),
                ))
                .absolute()
                .top(size(theme::SPACE_6))
                .right(size(theme::SPACE_6))
                .size(size(theme::SESSIONS_ICON_BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|s| s.bg(color(theme::BORDER_STRONG)))
                .aria_label("Dismiss")
                .child(codicon(
                    Codicon::Close,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.failed_attempts
                        .retain(|f| !(f.group == group && f.letter == letter));
                    cx.notify();
                }))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}

/// Whether a row of `attempt`'s group came before `session` in the list:
/// the group's header is already out.
fn rows_attempt_group_started(
    sessions: &[&Row],
    session: &Row,
    attempt: &coris_agent::attempts::AttemptOf,
) -> bool {
    sessions
        .iter()
        .take_while(|s| s.info.id != session.info.id)
        .any(|s| {
            s.info
                .attempt
                .as_ref()
                .is_some_and(|a| a.group == attempt.group)
        })
}

/// "▾ <title>" over a task's attempts, with Compare once two of them have
/// changes (`066` US1.5).
fn attempt_group_row(
    attempt: &coris_agent::attempts::AttemptOf,
    sessions: &[&Row],
    cx: &mut Context<Shell>,
) -> AnyElement {
    let members: Vec<&&Row> = sessions
        .iter()
        .filter(|s| {
            s.info
                .attempt
                .as_ref()
                .is_some_and(|a| a.group == attempt.group)
        })
        .collect();
    let title = members
        .first()
        .map(|s| s.info.title.clone())
        .unwrap_or_default();
    let changed = members
        .iter()
        .filter(|s| s.info.changes.added > 0 || s.info.changes.removed > 0)
        .count();
    let group = attempt.group.clone();
    div()
        .id(ElementId::Name(format!("attempt-group-{group}").into()))
        .h(theme::height(theme::ROW_HEIGHT))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .whitespace_nowrap()
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .child(div().text_color(color(theme::MUTED)).child("\u{25be}"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .when(changed >= 2, |row| {
            row.child(
                div()
                    .id(ElementId::Name(format!("attempt-compare-{group}").into()))
                    .px(size(theme::SPACE_6))
                    .rounded(size(theme::RADIUS_ICON_BUTTON))
                    .cursor_pointer()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::PRIMARY))
                    .hover(|b| b.bg(color(theme::ELEVATED)))
                    .child("Compare")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_compare(&group, window, cx)
                    }))
                    .test_support(),
            )
        })
        .test_support()
        .into_any_element()
}

/// The session's background tasks, also while it is Idle (`073` US1.5).
fn tasks(session: &Row) -> Option<AnyElement> {
    let tip = match session.tasks {
        0 => return None,
        1 => "1 background task".to_owned(),
        n => format!("{n} background tasks"),
    };
    Some(
        div()
            .id(row_id("session-tasks", &session.info.id))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(codicon(
                Codicon::Terminal,
                theme::TASK_ROW_ICON,
                theme::PRIMARY,
            ))
            .child(session.tasks.to_string())
            .aria_label(tip.clone())
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .test_support()
            .into_any_element(),
    )
}

/// The state of a split's session: "1 needs you" when a part does and it
/// does not itself.
fn lead_state(session: &Row) -> AnyElement {
    let needs = session.parts.iter().filter(|s| **s == PartState::NeedsUser);
    let needs = needs.count();
    if needs == 0 || session.pending > 0 {
        return state(session);
    }
    let text = format!("{needs} need{} you", if needs == 1 { "s" } else { "" });
    div()
        .id(row_id("split-needs", &session.info.id))
        .aria_label(text.clone())
        .flex_shrink_0()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::WARNING))
        .child(text)
        .test_support()
        .into_any_element()
}

fn state(session: &Row) -> AnyElement {
    let text = |label: String, token: u32| {
        div()
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(token))
            .child(label)
            .into_any_element()
    };
    if let Some((_, part, time)) = &session.part {
        let (label, token) = match part {
            PartState::Done => (format!("Done \u{b7} {time}"), theme::SUCCESS),
            PartState::NeedsUser => ("needs you".into(), theme::WARNING),
            PartState::Stopped => ("Stopped".into(), theme::MUTED),
            PartState::Failed(_) | PartState::NotStarted(_) => ("Failed".into(), theme::DANGER),
            _ => {
                let time = session.running_since.map(elapsed).unwrap_or_default();
                return div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_5))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(crate::split_view::state_icon(part))
                    .child(time)
                    .into_any_element();
            }
        };
        return div()
            .id(row_id("split-state", &session.info.id))
            .aria_label(label.clone())
            .child(text(label, token))
            .test_support()
            .into_any_element();
    }
    if session.pending > 0 {
        let (prefix, label, token) = if session.asks {
            ("session-answer", "Answer", theme::PRIMARY)
        } else if session.plan {
            ("session-plan", "Plan", theme::AGENT)
        } else {
            ("session-approve", "Approve", theme::AGENT)
        };
        return chip()
            .id(row_id(prefix, &session.info.id))
            .h(theme::room(theme::STATE_CHIP_HEIGHT, theme::TEXT_BASE))
            .border_color(color(if session.asks {
                theme::PRIMARY
            } else {
                theme::APPROVAL_BORDER
            }))
            .text_color(color(token))
            .child(label)
            .test_support()
            .into_any_element();
    }
    if session.review {
        return chip()
            .id(row_id("session-review", &session.info.id))
            .h(theme::room(theme::STATE_CHIP_HEIGHT, theme::TEXT_BASE))
            .border_color(color(theme::APPROVAL_BORDER))
            .text_color(color(theme::AGENT))
            .child("Review")
            .test_support()
            .into_any_element();
    }
    if session.pull_waits && !session.info.state.is_live_turn() {
        return text("Needs you".into(), theme::AGENT);
    }
    if let Some((note, tone)) = &session.tests_note
        && !session.info.state.is_live_turn()
    {
        // "Testing…" goes on: in the color of its spinner.
        let token = match tone {
            coris_agent::Tone::Plain => theme::PRIMARY,
            tone => crate::tests_line::tone(*tone),
        };
        return div()
            .id(row_id("session-tests", &session.info.id))
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(token))
            .aria_label(note.clone())
            .child(note.clone())
            .test_support()
            .into_any_element();
    }
    if let Some((note, failed)) = &session.attempt_note {
        return div()
            .id(row_id("session-attempt-state", &session.info.id))
            .flex_shrink_0()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(if *failed { theme::DANGER } else { theme::MUTED }))
            .aria_label(note.clone())
            .child(note.clone())
            .test_support()
            .into_any_element();
    }
    match &session.info.state {
        SessionState::Starting => text("Starting\u{2026}".into(), theme::MUTED),
        SessionState::Idle => text("Idle".into(), theme::MUTED),
        SessionState::Done => text("Ended".into(), theme::SUCCESS),
        SessionState::Failed { .. } => text("Failed".into(), theme::DANGER),
        SessionState::Running | SessionState::NeedsApproval => div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(size(theme::SPACE_5))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND))
            .child(dot(theme::AGENT, theme::DOT_SIZE))
            .child(session.running_since.map(elapsed).unwrap_or_default())
            .into_any_element(),
    }
}

/// The hover group of a folder header, for its "+".
const FOLDER_GROUP: &str = "session-folder";

/// "New session · Draft" with "<agent> · new worktree" under it, until the
/// draft's first message (US1b.3).
fn draft_row(detail: String, shown: bool, cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("session-draft")
        .group(ROW_GROUP)
        .relative()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .py(size(theme::SPACE_8))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .cursor_pointer()
        .when(shown, |row| row.bg(color(theme::SELECTED)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .italic()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child("New session"),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child("Draft"),
                ),
        )
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .truncate()
                .child(detail),
        )
        .child(
            div()
                .id("session-draft-close")
                .absolute()
                .top(size(theme::SPACE_6))
                .right(size(theme::SPACE_6))
                .size(size(theme::SESSIONS_ICON_BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .bg(color(theme::ELEVATED))
                .cursor_pointer()
                .invisible()
                .group_hover(ROW_GROUP, |s| s.visible())
                .child(codicon(
                    Codicon::Close,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.close_draft(cx);
                }))
                .test_support(),
        )
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open_draft(None, window, cx)))
        .test_support()
        .into_any_element()
}

/// "▸ Done <count>": the folded group of sessions marked as done, after the
/// folder groups (`027` US8.4).
fn done_header(open: bool, count: usize, cx: &mut Context<Shell>) -> AnyElement {
    div()
        .id("session-group-done")
        .mt(size(theme::SPACE_8))
        .h(theme::height(theme::ROW_HEIGHT))
        .pl(size(theme::SPACE_6))
        .pr(size(theme::SPACE_10))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .hover(|b| b.bg(color(theme::ELEVATED)))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .text_color(color(theme::MUTED))
        .child(if open { "\u{25be}" } else { "\u{25b8}" })
        .child("Done")
        .child(
            div()
                .font_weight(FontWeight::NORMAL)
                .child(count.to_string()),
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.done_open = !this.done_open;
            cx.notify();
        }))
        .test_support()
        .into_any_element()
}

/// A session in the Done group: its title in `muted` and "<folder> ·
/// <agent> · <state>" under it.
fn done_row(
    session: &Row,
    roots: &[(String, PathBuf)],
    selected: bool,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = session.info.id.clone();
    let folder = roots
        .iter()
        .find(|(_, root)| *root == session.info.folder)
        .map(|(name, _)| name.clone())
        .or_else(|| {
            let name = session.info.folder.file_name()?;
            Some(name.to_string_lossy().into_owned())
        })
        .unwrap_or_default();
    let state = match &session.info.state {
        SessionState::Starting => "Starting",
        SessionState::Idle => "Idle",
        SessionState::Running | SessionState::NeedsApproval => "Running",
        SessionState::Done => "Ended",
        SessionState::Failed { .. } => "Failed",
    };
    div()
        .id(row_id("session-done", &id))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_4))
        .py(size(theme::SPACE_8))
        .pl(size(theme::SPACE_12))
        .pr(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .cursor_pointer()
        .text_color(color(theme::MUTED))
        .when(selected, |row| row.bg(color(theme::SELECTED)))
        .hover(|row| row.bg(color(theme::ELEVATED)))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .truncate()
                .child(session.info.title.clone()),
        )
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::SUBTLE))
                .truncate()
                .child(format!(
                    "{folder} \u{b7} {} \u{b7} {state}",
                    session.info.agent_name
                )),
        )
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.select_session(&id, window, cx)
            }),
        )
        .test_support()
        .into_any_element()
}

/// "Agent · branch · +added −removed", the branch after a worktree icon, or
/// "Agent · in your working copy". "Agent · 3 parts" for the session of a
/// split (`090`), "Setting up the worktree · step 2 of 3" for its part.
fn detail(session: &Row, split_folded: Option<bool>, mono: &gpui_kit::SharedString) -> Div {
    if let Some((_, state @ PartState::SettingUp { .. }, _)) = &session.part {
        return div()
            .truncate()
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .child(state.word());
    }
    let mut row = div()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_4))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .when(session.info.attempt.is_none(), |row| {
            row.child(session.info.agent_name.clone()).child("\u{b7}")
        });
    row = match &session.info.workdir {
        // A long branch is cut, so what follows it stays in the row.
        SessionWorkdir::Worktree { branch, .. } => row
            .child(worktree_icon(row_id("session-worktree", &session.info.id)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .child(branch.clone()),
            ),
        SessionWorkdir::Project(_) if split_folded.is_some() => row,
        SessionWorkdir::Project(_) if session.info.run_mode == RunMode::Terminal => {
            row.child("in a terminal")
        }
        // What follows says more than where it works.
        SessionWorkdir::Project(_) if session.without.is_some() => row,
        SessionWorkdir::Project(_) => row.child("in your working copy"),
    };
    if let Some(without) = &session.without {
        if session.info.workdir.branch().is_some() || split_folded.is_some() {
            row = row.child("\u{b7}");
        }
        row = row.child(
            div()
                .id(row_id("session-without", &session.info.id))
                .min_w_0()
                .truncate()
                .child(format!("works without {without}"))
                .test_support(),
        );
    }
    if let Some(folded) = split_folded {
        if session.info.workdir.branch().is_some() {
            row = row.child("\u{b7}");
        }
        row = row.child(format!("{} parts", session.parts.len()));
        let done = session.parts.iter().filter(|s| **s == PartState::Done);
        let done = done.count();
        if folded && done > 0 {
            row = row.child(format!("\u{b7} {done} done"));
        }
    }
    if session.subagents > 0 {
        row = row
            .child("\u{b7}")
            .child(codicon(
                Codicon::Robot,
                theme::SESSIONS_BOT,
                theme::SUBAGENT,
            ))
            .child(
                div()
                    .id(row_id("session-subagents", &session.info.id))
                    .child(session.subagents.to_string())
                    .test_support(),
            );
    }
    let tally = &session.info.changes;
    if tally.added > 0 || tally.removed > 0 {
        row = row
            .child("\u{b7}")
            .child(
                div()
                    .text_color(color(theme::SUCCESS))
                    .child(format!("+{}", tally.added)),
            )
            .child(
                div()
                    .id(row_id("session-removed", &session.info.id))
                    .text_color(color(theme::DANGER))
                    .child(format!("\u{2212}{}", tally.removed))
                    .test_support(),
            );
    }
    row
}

/// The row's menu, floating at the pointer over the list so the rows under
/// it stay in place (`037`): what applies to the session's state.
pub(crate) fn row_menu(
    session: &SessionInfo,
    parts: &[crate::session_menu::Item],
    at: gpui_kit::Point<gpui_kit::Pixels>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = session.id.clone();
    let state = &session.state;
    let ended = state.is_ended();
    let mut items: Vec<(&'static str, &'static str, MenuAction)> = Vec::new();
    if session.run_mode == RunMode::Chat {
        items.push((
            "menu-terminal",
            "Open in terminal",
            MenuAction::OpenInTerminal,
        ));
        items.push(("menu-acp-log", "Show ACP log", MenuAction::ShowLog));
    }
    if !ended {
        items.push(("menu-end", "End session", MenuAction::End));
    }
    if !session.connected && !ended && session.run_mode == RunMode::Chat {
        items.push(("menu-reconnect", "Reconnect", MenuAction::Reconnect));
    }
    if matches!(state, SessionState::Failed { .. }) {
        items.push(("menu-retry", "Retry", MenuAction::Reconnect));
    }
    if ended && matches!(session.workdir, SessionWorkdir::Worktree { .. }) {
        items.push((
            "menu-remove-worktree",
            "Remove worktree",
            MenuAction::RemoveWorktree,
        ));
    }
    for item in parts {
        items.push((item.id(), item.label(), MenuAction::Parts(*item)));
    }
    if !state.is_live_turn() {
        items.push(("menu-close", "Close session", MenuAction::Close));
    }
    if ended {
        items.push(("menu-delete", "Delete session", MenuAction::Delete));
    }
    let mut menu = div()
        .id(row_id("session-menu", &id))
        .occlude()
        .min_w(size(theme::SESSION_MENU_WIDTH))
        .py(size(theme::SPACE_4))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_BUTTON))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .text_size(theme::text(theme::TEXT_SM));
    for (element, label, action) in items {
        let id = id.clone();
        menu = menu.child(
            div()
                .id(element)
                .h(theme::room(theme::ROW_HEIGHT_COMPACT, theme::TEXT_BASE))
                .px(size(theme::SPACE_10))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(|s| s.bg(color(theme::SELECTED)))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.session_menu = None;
                    this.session_menu_action(&id, action, window, cx)
                }))
                .test_support(),
        );
    }
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("session-menu-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.session_menu = None;
                    cx.notify();
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        this.session_menu = None;
                        cx.notify();
                    }),
                )
                .test_support(),
        )
        .child(deferred(anchored().position(at).child(menu.test_support())))
        .into_any_element()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuAction {
    OpenInTerminal,
    ShowLog,
    End,
    Reconnect,
    RemoveWorktree,
    /// Of the parts of its split (`090`).
    Parts(crate::session_menu::Item),
    Close,
    Delete,
}
