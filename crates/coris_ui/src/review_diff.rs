//! The Review diff (`030` User Story 3): a diff tab of every change a
//! session's agent made, each kept, rejected or undecided, with Undo and
//! keys. The decisions are the review store's (`coris_agent::ReviewStore`);
//! this module draws them and forwards the user's choices.

use std::collections::HashMap;
use std::path::Path;

use coris_agent::{ChangeRef, HunkState, SessionId};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::diff_view::{DiffId, DiffKey, ReviewItem, RowContext, row_base};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::chip;
use crate::{CenterTab, Shell};

/// The key context of a diff tab with focus (`030` R11).
pub(crate) const CONTEXT: &str = "DiffView";

fn id(text: String) -> ElementId {
    ElementId::Name(text.into())
}

/// "<n> changes in <m> files", counting undecided changes, with Reject all
/// and Keep all.
pub(crate) fn review_header(tab: DiffId, items: &[ReviewItem], cx: &Context<Shell>) -> AnyElement {
    let undecided: Vec<&ReviewItem> = items
        .iter()
        .filter(|i| i.state == HunkState::Pending)
        .collect();
    let mut files: Vec<&Path> = undecided.iter().map(|i| i.at.path.as_path()).collect();
    files.sort();
    files.dedup();
    let plural =
        |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let text = format!(
        "{} in {}",
        plural(undecided.len(), "change", "changes"),
        plural(files.len(), "file", "files")
    );
    let any = !undecided.is_empty();
    div()
        .id("review-header")
        .h(theme::height(theme::DIFF_HEADER_HEIGHT))
        .flex_shrink_0()
        .px(size(theme::SPACE_14))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .bg(color(theme::PANEL))
        .border_b_1()
        .border_color(color(theme::BORDER))
        .child(
            div()
                .id("review-count")
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .aria_label(text.clone())
                .child(text)
                .test_support(),
        )
        .when(any, |this| {
            this.child(
                chip()
                    .id("review-reject-all")
                    .cursor_pointer()
                    .child("Reject all")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.review_all(tab, false, window, cx)
                    }))
                    .test_support(),
            )
            .child(
                chip()
                    .id("review-keep-all")
                    .cursor_pointer()
                    .child("Keep all")
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.review_all(tab, true, window, cx)
                    }))
                    .test_support(),
            )
        })
        .test_support()
        .into_any_element()
}

/// The header of change `ix`: "<file> · @@ <line>,<count>" with Reject and
/// Keep, or "Kept" / "Rejected" with Undo once decided.
pub(crate) fn change_header(
    c: &RowContext,
    file: usize,
    hunk: usize,
    ix: usize,
    state: HunkState,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let tab = c.tab;
    let diff = &c.data.diffs[file];
    let h = &diff.hunks[hunk];
    let name = diff.path.to_string_lossy().replace('\\', "/");
    let title = format!("{name} \u{b7} @@ {},{}", h.new_start, h.new_lines);
    let focused = c.current == Some((file, hunk));
    let button = |kind: &'static str, label: &'static str, cx: &mut Context<Shell>| {
        chip()
            .id(id(format!("review-{kind}-{ix}")))
            .cursor_pointer()
            .child(label)
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| match kind {
                    "keep" => this.review_decide(tab, ix, true, window, cx),
                    "reject" => this.review_decide(tab, ix, false, window, cx),
                    _ => this.review_undo(tab, ix, window, cx),
                }),
            )
            .test_support()
    };
    let decided = match state {
        HunkState::Pending => None,
        HunkState::Kept => Some("Kept"),
        HunkState::Rejected => Some("Rejected"),
    };
    let header = row_base(&c.mono)
        .id(id(format!("review-change-{ix}")))
        .pl(size(theme::DIFF_HUNK_INSET))
        .pr(size(theme::SPACE_6))
        .gap(size(theme::SPACE_8))
        .bg(color(theme::ELEVATED))
        .border_1()
        .border_color(color(if focused {
            theme::PRIMARY
        } else {
            theme::ELEVATED
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(if decided.is_some() {
                    theme::MUTED
                } else {
                    theme::FOREGROUND
                }))
                .child(title),
        )
        .map(|this| match decided {
            Some(label) => this
                .child(
                    div()
                        .id(id(format!("review-state-{ix}")))
                        .aria_label(label)
                        .text_color(color(theme::MUTED))
                        .child(label)
                        .test_support(),
                )
                .child(button("undo", "Undo", cx)),
            None => this
                .child(button("reject", "Reject", cx))
                .child(button("keep", "Keep", cx)),
        })
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.diffs
                .update(cx, |d, cx| d.focus_change(tab, file, hunk, cx))
        }))
        .test_support()
        .into_any_element();
    match c.fixes.get(&ix) {
        Some(titles) => div()
            .w_full()
            .flex()
            .flex_col()
            .child(header)
            .child(made_for(ix, titles))
            .into_any_element(),
        None => header,
    }
}

/// "For: <finding>": what the agent was asked to fix with this change
/// (`087`).
fn made_for(ix: usize, titles: &[SharedString]) -> AnyElement {
    let said: SharedString = match titles {
        [one] => format!("For: {one}").into(),
        all => format!("For {} findings", all.len()).into(),
    };
    let all: SharedString = titles.join("\n").into();
    div()
        .id(id(format!("review-for-{ix}")))
        .aria_label(said.clone())
        .h(theme::height(theme::REVIEW_FOR_HEIGHT))
        .px(size(theme::SPACE_14))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .bg(color(theme::PANEL))
        .child(codicon(Codicon::CodeReview, theme::REVIEW_CHEVRON, theme::AGENT).flex_shrink_0())
        .child(div().min_w_0().truncate().child(said))
        .tooltip(move |window, cx| Tooltip::new(all.clone()).build(window, cx))
        .test_support()
        .into_any_element()
}

impl Shell {
    /// Opens or selects the Review diff of session `session` (`030`
    /// US3.1) and gives it focus.
    pub(crate) fn open_review(
        &mut self,
        session: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self
            .agents
            .read(cx)
            .session(session)
            .map(|s| s.info.workdir.dir().to_path_buf())
        else {
            return;
        };
        let key = DiffKey::Review {
            root,
            session: session.clone(),
        };
        let id = self.diffs.update(cx, |d, cx| d.open_texts(key, cx));
        self.refresh_review(id, cx);
        self.select_center(CenterTab::Diff(id), cx);
        if let Some(focus) = self.diffs.read(cx).tab(id).map(|t| t.focus.clone()) {
            window.focus(&focus, cx);
        }
    }

    /// Builds a Review tab's rows again when its session's review changed.
    pub(crate) fn refresh_review(&mut self, tab: DiffId, cx: &mut Context<Self>) {
        let Some((session, known)) = self.diffs.read(cx).tab(tab).and_then(|t| match &t.key {
            DiffKey::Review { session, .. } => Some((session.clone(), t.review_revision)),
            _ => None,
        }) else {
            return;
        };
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(&session) else {
            return;
        };
        let revision = s.review.revision();
        if known == Some(revision) {
            return;
        }
        let root = s.info.workdir.dir().to_path_buf();
        let title = s.info.title.clone();
        // One diff per turn and file, its path shown relative to the
        // working directory, or with the added folder it is in (`085`).
        let mut diffs = Vec::new();
        let mut files: Vec<(u32, std::path::PathBuf)> = Vec::new();
        for turn in s.review.turns() {
            for f in s.review.files(turn) {
                let mut diff = f.diff;
                diff.path = coris_agent::folders::shown(&f.path, &root, &s.info.extra_folders);
                files.push((turn, f.path));
                diffs.push(diff);
            }
        }
        let items: Vec<ReviewItem> = s
            .review
            .changes()
            .into_iter()
            .filter_map(|c| {
                let file = files
                    .iter()
                    .position(|(t, p)| *t == c.at.turn && *p == c.at.path)?;
                Some(ReviewItem {
                    file,
                    hunk: c.at.hunk,
                    state: c.state,
                    at: c.at,
                })
            })
            .collect();
        self.diffs.update(cx, |d, cx| {
            d.set_review(tab, diffs, items, revision, title, cx)
        });
    }

    /// The findings the turns were asked to fix, by the changes they made to
    /// the findings' files (`087` US3.4).
    pub(crate) fn fixes_of(&self, tab: DiffId, cx: &App) -> HashMap<usize, Vec<SharedString>> {
        let mut fixes = HashMap::new();
        let Some(t) = self.diffs.read(cx).tab(tab) else {
            return fixes;
        };
        let DiffKey::Review { session, .. } = &t.key else {
            return fixes;
        };
        let Some(s) = self.agents.read(cx).session(session) else {
            return fixes;
        };
        for (ix, item) in t.review.iter().enumerate() {
            let asked = s.findings.fixed_in(item.at.turn).iter();
            let titles: Vec<SharedString> = asked
                .filter_map(|r| Some(s.finding(r)?.1))
                .filter(|f| f.path.as_ref() == Some(&item.at.path))
                .map(|f| f.title.clone().into())
                .collect();
            if !titles.is_empty() {
                fixes.insert(ix, titles);
            }
        }
        fixes
    }

    /// Review on a finding that `turn` was asked to fix: the first change of
    /// that turn in its file, else in any (`087` US3.4).
    pub(crate) fn review_fix(
        &mut self,
        session: &SessionId,
        call: &str,
        finding: u32,
        turn: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = coris_agent::FindingRef {
            review: call.to_owned(),
            finding,
        };
        let path = self.finding_at(session, &at, cx).and_then(|(f, _)| f.path);
        self.open_review(session, window, cx);
        let CenterTab::Diff(id) = self.center else {
            return;
        };
        let change = self.diffs.read(cx).tab(id).and_then(|t| {
            let of_turn = || t.review.iter().filter(|i| i.at.turn == turn);
            of_turn()
                .find(|i| Some(&i.at.path) == path.as_ref())
                .or_else(|| of_turn().next())
                .map(|i| (i.file, i.hunk))
        });
        if let Some((file, hunk)) = change {
            self.diffs
                .update(cx, |d, cx| d.focus_change(id, file, hunk, cx));
        }
    }

    fn review_target(&self, tab: DiffId, ix: usize, cx: &App) -> Option<(SessionId, ChangeRef)> {
        let t = self.diffs.read(cx).tab(tab)?;
        let DiffKey::Review { session, .. } = &t.key else {
            return None;
        };
        Some((session.clone(), t.review.get(ix)?.at.clone()))
    }

    /// Keep or Reject change `ix` (`030` US3.3, US3.4).
    pub(crate) fn review_decide(
        &mut self,
        tab: DiffId,
        ix: usize,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((session, at)) = self.review_target(tab, ix, cx) else {
            return;
        };
        if keep {
            self.keep_review(&session, at.turn, Some(at.path), Some(at.hunk), cx);
        } else {
            self.reject_review(&session, at.turn, Some(at.path), Some(at.hunk), window, cx);
        }
        self.refresh_review(tab, cx);
    }

    /// Undo on change `ix` (`030` US3.5, US3.6).
    pub(crate) fn review_undo(
        &mut self,
        tab: DiffId,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((session, at)) = self.review_target(tab, ix, cx) else {
            return;
        };
        self.undo_review(&session, &at, window, cx);
        self.refresh_review(tab, cx);
    }

    /// Keep all or Reject all: every undecided change, each with its own
    /// Undo (`030` US3.7).
    pub(crate) fn review_all(
        &mut self,
        tab: DiffId,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let undecided: Vec<usize> = self
            .diffs
            .read(cx)
            .tab(tab)
            .map(|t| {
                t.review
                    .iter()
                    .enumerate()
                    .filter(|(_, i)| i.state == HunkState::Pending)
                    .map(|(ix, _)| ix)
                    .collect()
            })
            .unwrap_or_default();
        let targets: Vec<(SessionId, ChangeRef)> = undecided
            .into_iter()
            .rev()
            .filter_map(|ix| self.review_target(tab, ix, cx))
            .collect();
        for (session, at) in targets {
            if keep {
                self.keep_review(&session, at.turn, Some(at.path), Some(at.hunk), cx);
            } else {
                self.reject_review(&session, at.turn, Some(at.path), Some(at.hunk), window, cx);
            }
        }
        self.refresh_review(tab, cx);
    }

    /// The keep (`Some(true)`) or reject key on the focused change, then
    /// on to the next undecided one (`030` US3.9).
    pub(crate) fn review_key(
        &mut self,
        tab: DiffId,
        keep: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focused = self.diffs.read(cx).tab(tab).and_then(|t| {
            let current = t.current?;
            t.review
                .iter()
                .position(|i| (i.file, i.hunk) == current && i.state == HunkState::Pending)
        });
        let Some(ix) = focused else {
            self.review_move(tab, true, cx);
            return;
        };
        if let Some(keep) = keep {
            self.review_decide(tab, ix, keep, window, cx);
        }
        self.review_move(tab, true, cx);
    }

    /// Alt ↓ / Alt ↑: focus the next or previous undecided change (`030`
    /// US3.8).
    pub(crate) fn review_move(&mut self, tab: DiffId, forward: bool, cx: &mut Context<Self>) {
        let Some((session, from)) = self.diffs.read(cx).tab(tab).and_then(|t| {
            let DiffKey::Review { session, .. } = &t.key else {
                return None;
            };
            let from = t.current.and_then(|c| {
                t.review
                    .iter()
                    .find(|i| (i.file, i.hunk) == c)
                    .map(|i| i.at.clone())
            });
            Some((session.clone(), from))
        }) else {
            return;
        };
        let next = self
            .agents
            .read(cx)
            .session(&session)
            .and_then(|s| s.review.next_undecided(from.as_ref(), forward));
        let place = next.and_then(|at| {
            let t = self.diffs.read(cx).tab(tab)?;
            t.review
                .iter()
                .find(|i| i.at == at)
                .map(|i| (i.file, i.hunk))
        });
        if let Some((file, hunk)) = place {
            self.diffs
                .update(cx, |d, cx| d.focus_change(tab, file, hunk, cx));
        }
    }
}
