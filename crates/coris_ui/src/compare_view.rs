//! Compare attempts (`066` US2): an editor tab with a column per attempt of
//! a task (changes, tests, time, tokens, Keep), the files any of them
//! touched, and a read-only three-way view of one file. The numbers come
//! from `coris_git` and the sessions; `coris_agent::attempts` shapes them.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_agent::attempts::{self, FileRow, FileSize};
use coris_agent::{SessionId, SessionWorkdir};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};

/// The open Compare tab: one at a time.
pub(crate) struct CompareTab {
    pub group: String,
    pub title: String,
    pub columns: Vec<Column>,
    pub rows: Vec<FileRow>,
    /// The two attempts the three-way view shows, by column.
    pub pair: (usize, usize),
    pub file: Option<ThreeWay>,
}

/// One attempt's column.
pub(crate) struct Column {
    pub id: SessionId,
    pub letter: char,
    pub agent: String,
    pub worktree: PathBuf,
    pub base: String,
    pub running: bool,
    /// `None` until the diff is read.
    pub files: Option<Vec<(PathBuf, FileSize)>>,
    /// The last test run's text and whether anything failed.
    pub tests: Option<(String, bool)>,
    pub time: String,
    pub tokens: Option<String>,
}

/// An attempt that did not start, shown in its group with the reason
/// (`066` US1.6) until dismissed.
pub(crate) struct FailedAttempt {
    pub group: String,
    pub letter: char,
    pub agent: String,
    pub branch: String,
    pub reason: String,
}

/// A file of two attempts beside their common base.
pub(crate) struct ThreeWay {
    pub path: PathBuf,
    /// Base, then the pair's two attempts: their names and texts.
    pub panes: [(String, String); 3],
}

/// Unix milliseconds now.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What one file of a diff counts for in Compare.
fn file_size(diff: &coris_git::FileDiff) -> FileSize {
    if diff.new_file {
        FileSize::New(diff.added)
    } else if diff.deleted_file {
        FileSize::Deleted
    } else {
        FileSize::Changed {
            added: diff.added,
            removed: diff.removed,
        }
    }
}

/// The changes of `worktree` since `base`: commits, uncommitted and new
/// files alike (SC-003).
fn worktree_files(worktree: &Path, base: &str) -> Option<Vec<(PathBuf, FileSize)>> {
    use coris_git::Repository as _;
    let diffs = coris_git::GitRepository::open(worktree)
        .and_then(|r| r.diff_to(base))
        .ok()?;
    let mut files: Vec<(PathBuf, FileSize)> = diffs
        .iter()
        .map(|d| (d.path.clone(), file_size(d)))
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    Some(files)
}

impl Shell {
    /// An attempt's worktree or agent did not start: its group lists it.
    pub(crate) fn attempt_failed(
        &mut self,
        request: &crate::new_session::Request,
        reason: String,
        cx: &mut Context<Self>,
    ) {
        let Some(attempt) = &request.attempt else {
            return;
        };
        let agent = self
            .agents
            .read(cx)
            .registry()
            .get(&request.agent_id)
            .map_or_else(|| request.agent_id.clone(), |e| e.definition.name.clone());
        self.failed_attempts.push(FailedAttempt {
            group: attempt.group.clone(),
            letter: attempt.letter,
            agent,
            branch: request
                .worktree
                .as_ref()
                .map(|w| w.0.clone())
                .unwrap_or_default(),
            reason,
        });
        cx.notify();
    }

    /// The last test run of an attempt: the agent's own, or a task run in
    /// its worktree, whichever ended last (FR-007). Its counts when the
    /// output gives them, else whether it passed.
    pub(crate) fn last_test(
        &self,
        entries: &[coris_agent::Entry],
        worktree: &Path,
    ) -> Option<(u64, Result<attempts::TestCounts, bool>)> {
        let now = now_ms();
        let instant_now = std::time::Instant::now();
        let agent_test = attempts::last_agent_test(entries);
        let task_test = self
            .tasks
            .runs
            .runs()
            .iter()
            .filter(|r| r.dir.starts_with(worktree) && r.state.ended())
            .filter(|r| attempts::is_test_command(&r.command) || r.name.contains("test"))
            .map(|r| {
                let ago = instant_now.saturating_duration_since(r.started).as_millis() as u64;
                let secs = match r.state {
                    coris_project::tasks::RunState::Passed { secs }
                    | coris_project::tasks::RunState::Failed { secs, .. }
                    | coris_project::tasks::RunState::Stopped { secs } => secs,
                    coris_project::tasks::RunState::Running
                    | coris_project::tasks::RunState::Waiting
                    | coris_project::tasks::RunState::NotRun => 0,
                };
                let passed = matches!(r.state, coris_project::tasks::RunState::Passed { .. });
                let result = r
                    .output
                    .as_deref()
                    .and_then(attempts::test_counts)
                    .ok_or(passed);
                (now.saturating_sub(ago) + secs * 1000, result)
            })
            .max_by_key(|(at, _)| *at);
        match (agent_test, task_test) {
            (Some(a), Some(t)) => Some(if a.0 >= t.0 { a } else { t }),
            (a, t) => a.or(t),
        }
    }

    /// The sessions of an attempt group still listed, A to D.
    fn attempt_members(&self, group: &str, cx: &gpui_kit::App) -> Vec<Column> {
        let agents = self.agents.read(cx);
        let mut columns: Vec<Column> = agents
            .sessions()
            .iter()
            .filter(|s| !s.info.closed && !s.info.done)
            .filter_map(|s| {
                let attempt = s.info.attempt.as_ref().filter(|a| a.group == group)?;
                let SessionWorkdir::Worktree { worktree, .. } = &s.info.workdir else {
                    return None;
                };
                let entries = s.conversation.entries();
                let last = self.last_test(entries, worktree);
                let tests = last.map(|(_, result)| match result {
                    Ok(counts) => (counts.text(), counts.failed > 0),
                    Err(true) => ("Passed".to_owned(), false),
                    Err(false) => ("Failed".to_owned(), true),
                });
                Some(Column {
                    id: s.info.id.clone(),
                    letter: attempt.letter,
                    agent: s.info.agent_name.clone(),
                    worktree: worktree.clone(),
                    base: attempt.base.clone(),
                    running: s.info.state.is_live_turn(),
                    files: None,
                    tests,
                    time: coris_project::tasks::runs::duration_text(attempts::working_secs(
                        entries,
                    )),
                    tokens: attempts::tokens_text(&s.info.usage),
                })
            })
            .collect();
        columns.sort_by_key(|c| c.letter);
        columns
    }

    /// Compare on a group's row: the tab, its numbers read anew.
    pub(crate) fn open_compare(
        &mut self,
        group: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self
            .agents
            .read(cx)
            .sessions()
            .iter()
            .find(|s| s.info.attempt.as_ref().is_some_and(|a| a.group == group))
            .map(|s| s.info.title.clone())
            .unwrap_or_default();
        if self.compare.as_ref().is_none_or(|c| c.group != group) {
            self.compare = Some(CompareTab {
                group: group.to_owned(),
                title,
                columns: Vec::new(),
                rows: Vec::new(),
                pair: (0, 1),
                file: None,
            });
        }
        self.reload_compare(window, cx);
        self.select_center(CenterTab::Compare, cx);
    }

    /// Reads every attempt's changes again: on open, and when one of them
    /// ends a turn (US2.5).
    pub(crate) fn reload_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.compare.as_ref().map(|c| c.group.clone()) else {
            return;
        };
        let mut columns = self.attempt_members(&group, cx);
        if let Some(compare) = &mut self.compare {
            // Keep the sizes on screen while they are read again.
            for column in &mut columns {
                column.files = compare
                    .columns
                    .iter()
                    .find(|c| c.id == column.id)
                    .and_then(|c| c.files.clone());
            }
            compare.columns = columns;
        }
        let jobs: Vec<(PathBuf, String)> = self
            .compare
            .iter()
            .flat_map(|c| &c.columns)
            .map(|c| (c.worktree.clone(), c.base.clone()))
            .collect();
        let task = cx.background_executor().spawn(async move {
            jobs.iter()
                .map(|(worktree, base)| worktree_files(worktree, base))
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let files = task.await;
            this.update(cx, |this, cx| {
                let Some(compare) = this.compare.as_mut().filter(|c| c.group == group) else {
                    return;
                };
                for (column, files) in compare.columns.iter_mut().zip(files) {
                    column.files = Some(files.unwrap_or_default());
                }
                let lists: Vec<Vec<(PathBuf, FileSize)>> = compare
                    .columns
                    .iter()
                    .map(|c| c.files.clone().unwrap_or_default())
                    .collect();
                compare.rows = attempts::file_rows(&lists);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A session ended a turn: an open Compare of its group reads again.
    pub(crate) fn compare_session_changed(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let member = self.compare.as_ref().is_some_and(|c| {
            self.agents
                .read(cx)
                .session(id)
                .and_then(|s| s.info.attempt.as_ref())
                .is_some_and(|a| a.group == c.group)
        });
        if member {
            self.reload_compare(window, cx);
        }
    }

    pub(crate) fn close_compare(&mut self, cx: &mut Context<Self>) {
        self.compare = None;
        if self.center == CenterTab::Compare {
            self.center = match self.previous {
                CenterTab::Compare => CenterTab::Chat,
                other => self.live_tab(other, cx),
            };
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// The pair the three-way view shows, for more than two attempts.
    fn pick_compare_side(&mut self, left: bool, column: usize, cx: &mut Context<Self>) {
        if let Some(compare) = &mut self.compare {
            let (a, b) = compare.pair;
            compare.pair = match left {
                true if column != b => (column, b),
                false if column != a => (a, column),
                _ => (a, b),
            };
            compare.file = None;
            cx.notify();
        }
    }

    /// A file row: base and the pair side by side, read-only (US2.3).
    fn open_compare_file(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        use coris_git::Repository as _;
        let Some(compare) = &self.compare else {
            return;
        };
        let (a, b) = compare.pair;
        let (Some(left), Some(right)) = (compare.columns.get(a), compare.columns.get(b)) else {
            return;
        };
        let names = [
            "Base".to_owned(),
            format!("{} \u{b7} {}", left.letter, left.agent),
            format!("{} \u{b7} {}", right.letter, right.agent),
        ];
        let (base, wl, wr) = (
            left.base.clone(),
            left.worktree.clone(),
            right.worktree.clone(),
        );
        let p = path.clone();
        let task = cx.background_executor().spawn(async move {
            let base_text = coris_git::GitRepository::open(&wl)
                .and_then(|r| r.file_at(&coris_git::CommitId(base), &p, 2 * 1024 * 1024))
                .map(|t| match t {
                    coris_git::FileText::Text(text) => text,
                    _ => String::new(),
                })
                .unwrap_or_default();
            let read = |root: &Path| std::fs::read_to_string(root.join(&p)).unwrap_or_default();
            [base_text, read(&wl), read(&wr)]
        });
        cx.spawn_in(window, async move |this, cx| {
            let [base, left, right] = task.await;
            this.update(cx, |this, cx| {
                if let Some(compare) = &mut this.compare {
                    let [n0, n1, n2] = names;
                    compare.file = Some(ThreeWay {
                        path,
                        panes: [(n0, base), (n1, left), (n2, right)],
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Keep <letter> (US2.4): that attempt becomes the session, the others
    /// are archived with their branches kept and their worktrees removed
    /// unless they have uncommitted changes, and the kept one's changes
    /// open. Nothing is merged (FR-006).
    pub(crate) fn keep_attempt(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(compare) = self.compare.as_ref() else {
            return;
        };
        let others: Vec<SessionId> = compare
            .columns
            .iter()
            .filter(|c| c.id != *id)
            .map(|c| c.id.clone())
            .collect();
        let title = self.about_session("Keep", id, cx);
        let (id, archived) = (id.clone(), others.clone());
        self.ask_about_tasks(
            &others,
            (title, "Keep"),
            Rc::new(move |this, window, cx| this.keep_only(&id, &archived, window, cx)),
            window,
            cx,
        );
    }

    fn keep_only(
        &mut self,
        id: &SessionId,
        others: &[SessionId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = id.clone();
        self.agents
            .update(cx, |a, cx| a.set_attempt(&kept, None, cx));
        for other in others {
            let info = self.agents.read(cx).session(other).map(|s| s.info.clone());
            let Some(info) = info else { continue };
            self.agents
                .update(cx, |a, cx| a.set_attempt(other, None, cx));
            let SessionWorkdir::Worktree {
                project,
                worktree,
                branch,
                ..
            } = info.workdir
            else {
                continue;
            };
            let runs: Vec<crate::worktree_run::RunningCommand> = self
                .agents
                .read(cx)
                .runs
                .iter()
                .filter(|r| r.session == *other)
                .cloned()
                .collect();
            let changed = coris_git::changed_files(&worktree).unwrap_or(0);
            let choice = crate::dialog::ArchiveChoice {
                remove_worktree: changed == 0,
                delete_branch: false,
                stop: (0..runs.len()).collect(),
            };
            self.run_archive(
                other,
                choice,
                &runs,
                (project, worktree, branch),
                changed,
                window,
                cx,
            );
        }
        self.close_compare(cx);
        self.select_session(&kept, window, cx);
        self.open_kept_changes(&kept, cx);
    }

    /// The kept attempt's changes in a diff tab, when its worktree is
    /// listed in the git panel.
    fn open_kept_changes(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let worktree = match self.agents.read(cx).session(id).map(|s| &s.info.workdir) {
            Some(SessionWorkdir::Worktree { worktree, .. }) => worktree.clone(),
            _ => return,
        };
        let repo = self
            .git
            .read(cx)
            .repos
            .iter()
            .position(|b| b.root == worktree);
        if let Some(repo) = repo {
            self.open_diff(
                crate::git_panel::OpenDiff {
                    repo,
                    path: None,
                    side: coris_git::DiffSide::Unstaged,
                },
                cx,
            );
        }
    }

    /// The Compare tab's body.
    pub(crate) fn compare_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(compare) = &self.compare else {
            return div().into_any_element();
        };
        let mono = Fonts::mono(cx);
        let label = |text: &'static str| {
            div()
                .h(theme::height(theme::ROW_HEIGHT))
                .flex()
                .items_center()
                .text_color(color(theme::MUTED))
                .child(text)
        };
        let names = div()
            .w(size(theme::COMPARE_LABEL_WIDTH))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(label(""))
            .child(label("Changes"))
            .child(label("Tests"))
            .child(label("Time"))
            .child(label("Tokens"));
        let mut columns = div().flex().gap(size(theme::SPACE_16)).child(names);
        for column in &compare.columns {
            let id = column.id.clone();
            let letter = column.letter;
            let cell = |id: String| {
                div()
                    .id(ElementId::Name(id.into()))
                    .h(theme::height(theme::ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_4))
            };
            let tokens = column.tokens.clone().unwrap_or_else(|| "\u{2014}".into());
            let changes = match &column.files {
                Some(files) => attempts::changes_text(files),
                None => "\u{2026}".to_owned(),
            };
            let tests =
                match &column.tests {
                    None => cell(format!("compare-tests-{letter}"))
                        .aria_label("\u{2014}")
                        .child("\u{2014}"),
                    Some((text, failed)) => {
                        let (good, bad) = match text.split_once(", ") {
                            Some((good, bad)) => (Some(good.to_owned()), bad.to_owned()),
                            None if *failed => (None, text.clone()),
                            None => (Some(text.clone()), String::new()),
                        };
                        cell(format!("compare-tests-{letter}"))
                            .aria_label(text.clone())
                            .children(good.map(|g| {
                                div().child(if bad.is_empty() { g } else { format!("{g},") })
                            }))
                            .when(!bad.is_empty(), |c| {
                                c.child(div().text_color(color(theme::DANGER)).child(bad))
                            })
                    }
                };
            columns = columns.child(
                div()
                    .id(ElementId::Name(format!("compare-column-{letter}").into()))
                    .min_w(size(theme::COMPARE_COLUMN_WIDTH))
                    .flex()
                    .flex_col()
                    .child(
                        cell(format!("compare-head-{letter}"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(format!("{letter} \u{b7} {}", column.agent))
                            .test_support(),
                    )
                    .child(
                        cell(format!("compare-changes-{letter}"))
                            .aria_label(changes.clone())
                            .child(changes)
                            .test_support(),
                    )
                    .child(tests.test_support())
                    .child(
                        cell(format!("compare-time-{letter}"))
                            .aria_label(column.time.clone())
                            .child(column.time.clone())
                            .test_support(),
                    )
                    .child(
                        cell(format!("compare-tokens-{letter}"))
                            .aria_label(tokens.clone())
                            .child(tokens)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(format!("compare-keep-{letter}").into()))
                            .mt(size(theme::SPACE_8))
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_12))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .border_1()
                            .border_color(color(theme::BORDER_STRONG))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(format!("Keep {letter}"))
                            .when(column.running, |b| {
                                b.opacity(theme::DISABLED_OPACITY).cursor_default()
                            })
                            .when(!column.running, |b| {
                                b.cursor_pointer()
                                    .hover(|b| b.bg(color(theme::ELEVATED)))
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            this.keep_attempt(&id, window, cx)
                                        },
                                    ))
                            })
                            .test_support(),
                    ),
            );
        }
        let pair = compare.pair;
        let picker = (compare.columns.len() > 2).then(|| {
            let side = |left: bool, cx: &mut Context<Self>| {
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_4))
                    .child(if left { "Left" } else { "Right" });
                for (i, column) in compare.columns.iter().enumerate() {
                    let on = if left { pair.0 == i } else { pair.1 == i };
                    let which = if left { "left" } else { "right" };
                    row = row.child(
                        div()
                            .id(ElementId::Name(
                                format!("compare-{which}-{}", column.letter).into(),
                            ))
                            .px(size(theme::SPACE_6))
                            .rounded(size(theme::RADIUS_ICON_BUTTON))
                            .cursor_pointer()
                            .when(on, |b| b.bg(color(theme::SELECTED)))
                            .hover(|b| b.bg(color(theme::ELEVATED)))
                            .child(column.letter.to_string())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.pick_compare_side(left, i, cx)
                            }))
                            .test_support(),
                    );
                }
                row
            };
            div()
                .flex()
                .gap(size(theme::SPACE_16))
                .text_color(color(theme::MUTED))
                .child(side(true, cx))
                .child(side(false, cx))
        });
        let mut files = div().flex().flex_col();
        for (n, row) in compare.rows.iter().enumerate() {
            let path = row.path.clone();
            let mut line = div()
                .id(ElementId::Name(format!("compare-file-{n}").into()))
                .h(theme::height(theme::ROW_HEIGHT))
                .px(size(theme::SPACE_8))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_16))
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .hover(|b| b.bg(color(theme::ELEVATED)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .child(row.path.display().to_string()),
                );
            for (i, size_of) in row.sizes.iter().enumerate() {
                let text = size_of.map_or_else(|| "\u{2014}".to_owned(), |s| s.text());
                line = line.child(
                    div()
                        .id(ElementId::Name(format!("compare-file-{n}-{i}").into()))
                        .w(size(theme::COMPARE_COLUMN_WIDTH))
                        .text_color(color(match size_of {
                            None => theme::SUBTLE,
                            Some(FileSize::Deleted) => theme::DANGER,
                            Some(_) => theme::FOREGROUND,
                        }))
                        .aria_label(text.clone())
                        .child(text)
                        .test_support(),
                );
            }
            files = files.child(
                line.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_compare_file(path.clone(), window, cx)
                }))
                .test_support(),
            );
        }
        let three_way = compare.file.as_ref().map(|file| {
            let mut panes = div()
                .id("compare-three-way")
                .flex()
                .gap(size(theme::SPACE_8))
                .min_h(size(theme::COMPARE_VIEW_HEIGHT));
            for (i, (name, text)) in file.panes.iter().enumerate() {
                panes = panes.child(
                    div()
                        .id(ElementId::Name(format!("compare-pane-{i}").into()))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .border_1()
                        .border_color(color(theme::BORDER))
                        .rounded(size(theme::RADIUS_BUTTON))
                        .child(
                            div()
                                .px(size(theme::SPACE_8))
                                .py(size(theme::SPACE_4))
                                .border_b_1()
                                .border_color(color(theme::BORDER))
                                .text_color(color(theme::MUTED))
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(format!("compare-pane-text-{i}").into()))
                                .flex_1()
                                .overflow_scroll()
                                .p(size(theme::SPACE_8))
                                .font_family(mono.clone())
                                .text_size(theme::code(theme::TEXT_SM))
                                .whitespace_nowrap()
                                .children(text.lines().map(|l| div().child(l.to_owned())))
                                .test_support(),
                        )
                        .test_support(),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_6))
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(file.path.display().to_string()),
                )
                .child(panes.test_support())
        });
        div()
            .id("compare-view")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(size(theme::SPACE_16))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_16))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(theme::FOREGROUND))
            .child(columns)
            .children(picker)
            .child(
                div()
                    .id("compare-hint")
                    .text_color(color(theme::MUTED))
                    .child(match compare.columns.len() {
                        0..=2 => "Click a file to see A and B side by side".to_owned(),
                        _ => "Click a file to see the two attempts picked side by side".to_owned(),
                    })
                    .test_support(),
            )
            .child(files)
            .children(three_way)
            .test_support()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_counts_its_lines_and_a_deleted_one_none() {
        let diff = |new_file, deleted_file| coris_git::FileDiff {
            path: PathBuf::from("a.rs"),
            old_path: None,
            side: coris_git::DiffSide::Proposed,
            status: coris_git::ChangeKind::Modified,
            binary: false,
            hunks: Vec::new(),
            old_text: None,
            new_text: None,
            added: 4,
            removed: 1,
            new_file,
            deleted_file,
            old_mode: 0,
            new_mode: 0,
        };
        assert_eq!(file_size(&diff(true, false)), FileSize::New(4));
        assert_eq!(file_size(&diff(false, true)), FileSize::Deleted);
        assert_eq!(
            file_size(&diff(false, false)),
            FileSize::Changed {
                added: 4,
                removed: 1
            }
        );
    }
}

#[cfg(test)]
mod window_tests {
    use std::path::{Path, PathBuf};

    use coris_agent::testing::{Script, Step};
    use coris_agent::{SessionId, SessionWorkdir};
    use gpui_kit::TestAppContext;

    use crate::agent_sessions::window_tests::{
        agents, git, open_with, pick, repo, type_task, wait_idle, wait_until,
    };
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present, with};

    fn settings(trees: &Path) -> String {
        format!(
            r#""sessions": {{ "worktree_location": {} }}"#,
            serde_json::Value::from(trees.display().to_string())
        )
    }

    fn prompts(log: &Script) -> usize {
        log.calls()
            .into_iter()
            .filter(|c| c.starts_with("session/prompt:"))
            .count()
    }

    /// The attempts of the window, A first: id, branch, worktree, group.
    fn attempts(cx: &mut TestAppContext, o: &Opened) -> Vec<(SessionId, String, PathBuf, String)> {
        let agents = agents(cx, o);
        cx.update(|cx| {
            let mut out: Vec<_> = agents
                .read(cx)
                .sessions()
                .iter()
                .filter_map(|s| {
                    let a = s.info.attempt.as_ref()?;
                    let SessionWorkdir::Worktree {
                        branch, worktree, ..
                    } = &s.info.workdir
                    else {
                        return None;
                    };
                    Some((
                        a.letter,
                        (
                            s.info.id.clone(),
                            branch.clone(),
                            worktree.clone(),
                            a.group.clone(),
                        ),
                    ))
                })
                .collect();
            out.sort_by_key(|(l, _)| *l);
            out.into_iter().map(|(_, a)| a).collect()
        })
    }

    /// "fix the bug" started with the fake agent twice from New session.
    fn start_two(cx: &mut TestAppContext, steps: Vec<Step>) -> (Opened, Script, tempfile::TempDir) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", steps);
        let log = script.clone();
        let o = open_with(cx, script, &settings(&trees_path), repo);
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-worktree");
        click(cx, o.window, "draft-add-attempt");
        assert!(present(cx, o.window, "draft-attempt-0"));
        type_task(cx, o.window, "fix the bug");
        assert_eq!(
            label(cx, o.window, "new-session-summary"),
            "2 attempts, one worktree each"
        );
        assert_eq!(label(cx, o.window, "draft-send"), "Start both");
        click(cx, o.window, "draft-send");
        wait_until(cx, "both attempts", |cx| attempts(cx, &o).len() == 2);
        wait_until(cx, "both first messages", |_| prompts(&log) == 2);
        for (id, ..) in attempts(cx, &o) {
            wait_idle(cx, &o, &id);
        }
        (o, log, trees)
    }

    #[gpui_kit::test]
    fn the_folder_itself_takes_one_agent_only(cx: &mut TestAppContext) {
        let o = open_with(cx, Script::new(), "", repo);
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-worktree");
        click(cx, o.window, "draft-add-attempt");
        click(cx, o.window, "draft-add-attempt");
        assert!(present(cx, o.window, "draft-attempt-1"));
        assert_eq!(label(cx, o.window, "draft-send"), "Start all");
        click(cx, o.window, "draft-attempt-remove-1");
        assert!(!present(cx, o.window, "draft-attempt-1"));
        pick(cx, &o, "draft-where", "draft-where-folder");
        assert!(!present(cx, o.window, "draft-attempt-0"));
        // Disabled: a click adds nothing.
        click(cx, o.window, "draft-add-attempt");
        assert!(!present(cx, o.window, "draft-attempt-0"));
    }

    #[gpui_kit::test]
    fn an_attempt_that_fails_shows_why_and_the_other_starts(cx: &mut TestAppContext) {
        let trees = tempfile::tempdir().unwrap();
        let trees_path = std::fs::canonicalize(trees.path()).unwrap();
        let script = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
        let log = script.clone();
        let o = open_with(cx, script, &settings(&trees_path), repo);
        click(cx, o.window, "new-session");
        pick(cx, &o, "draft-agent", "draft-agent-fake");
        pick(cx, &o, "draft-where", "draft-where-worktree");
        click(cx, o.window, "draft-add-attempt");
        type_task(cx, o.window, "fix the bug");
        // B's worktree directory is taken: git refuses to add it there.
        let draft = cx.update(|cx| o.shell.read(cx).draft.clone().unwrap());
        let branch = cx.update(|cx| draft.read(cx).branch.read(cx).value().to_string());
        let name = o.proj().file_name().unwrap().to_string_lossy().into_owned();
        let taken = coris_agent::worktree_dir(&trees_path, &name, &format!("{branch}-b"));
        write(&taken, "busy.txt", "x");
        click(cx, o.window, "draft-send");
        wait_until(cx, "A", |cx| attempts(cx, &o).len() == 1);
        wait_until(cx, "A's first message", |_| prompts(&log) == 1);
        let group = attempts(cx, &o)[0].3.clone();
        let key = format!("{group}-B");
        wait_until(cx, "B's row", |cx| {
            present(cx, o.window, &format!("attempt-failed-{key}"))
        });
        assert!(!label(cx, o.window, &format!("attempt-failed-reason-{key}")).is_empty());
        click(cx, o.window, &format!("attempt-failed-close-{key}"));
        assert!(!present(cx, o.window, &format!("attempt-failed-{key}")));
    }

    #[gpui_kit::test]
    fn two_attempts_start_on_branches_of_their_own_under_one_row(cx: &mut TestAppContext) {
        let (o, _log, _trees) = start_two(cx, vec![Step::say("", &["ok"])]);
        let list = attempts(cx, &o);
        let (a, b) = (&list[0], &list[1]);
        assert_eq!(
            label(cx, o.window, &format!("session-attempt-state-{}", a.0.0)),
            "Done \u{b7} 0s"
        );
        assert!(b.1 == format!("{}-b", a.1), "{} then {}", a.1, b.1);
        assert!(a.2.is_dir() && b.2.is_dir() && a.2 != b.2);
        // The same base commit for both.
        let base = |cx: &mut TestAppContext, id: &SessionId| {
            let agents = agents(cx, &o);
            cx.update(|cx| {
                agents
                    .read(cx)
                    .session(id)
                    .unwrap()
                    .info
                    .attempt
                    .clone()
                    .unwrap()
                    .base
            })
        };
        let base_a = base(cx, &a.0);
        assert!(!base_a.is_empty());
        assert_eq!(base_a, base(cx, &b.0));
        assert!(present(cx, o.window, &format!("attempt-group-{}", a.3)));
        // No changes yet: no Compare.
        assert!(!present(cx, o.window, &format!("attempt-compare-{}", a.3)));
    }

    #[gpui_kit::test]
    fn compare_shows_each_attempt_and_keep_archives_the_others(cx: &mut TestAppContext) {
        let tests = Step::tool(
            "t1",
            coris_agent::ToolKind::Run,
            "cargo test",
            coris_agent::ToolStatus::Failed,
        )
        .command("cargo test")
        .output(&["test result: FAILED. 11 passed; 1 failed; 0 ignored"]);
        let (o, _log, _trees) = start_two(cx, vec![tests, Step::say("", &["ok"])]);
        let list = attempts(cx, &o);
        let (a, b) = (list[0].clone(), list[1].clone());
        assert_eq!(
            label(cx, o.window, &format!("session-attempt-state-{}", a.0.0)),
            "1 test failed"
        );
        write(&a.2, "README.md", "# proj\nmore\n");
        write(&a.2, "new.txt", "x\ny\n");
        // B commits its change: its worktree is clean.
        write(&b.2, "README.md", "# other\n");
        git(&b.2, &["add", "-A"]);
        git(&b.2, &["commit", "-q", "-m", "b"]);
        let group = a.3.clone();
        with(cx, o.window, |window, cx| {
            let shell = o.shell.clone();
            shell.update(cx, |s, cx| s.open_compare(&group, window, cx))
        });
        wait_until(cx, "the sizes", |cx| {
            label(cx, o.window, "compare-changes-B").starts_with('+')
        });
        assert_eq!(
            label(cx, o.window, "compare-changes-A"),
            "+3 \u{2212}0 \u{b7} 2 files"
        );
        assert_eq!(
            label(cx, o.window, "compare-changes-B"),
            "+1 \u{2212}1 \u{b7} 1 file"
        );
        assert_eq!(
            label(cx, o.window, "compare-tests-A"),
            "11 passed, 1 failed"
        );
        assert_eq!(label(cx, o.window, "compare-tokens-A"), "\u{2014}");
        // README.md then new.txt; B never touched new.txt.
        assert_eq!(label(cx, o.window, "compare-file-0-0"), "+1 \u{2212}0");
        assert_eq!(label(cx, o.window, "compare-file-1-0"), "new");
        assert_eq!(label(cx, o.window, "compare-file-1-1"), "\u{2014}");

        click(cx, o.window, "compare-file-0");
        wait_until(cx, "the three-way view", |cx| {
            present(cx, o.window, "compare-three-way")
        });
        assert!(present(cx, o.window, "compare-pane-2"));

        // B's background task is named first (`073` FR-006).
        crate::background_tasks::tests::give_task(cx, &o, &b.0);
        click(cx, o.window, "compare-keep-A");
        assert_eq!(
            label(cx, o.window, "dialog-tasks"),
            "1 background task will stop: pnpm dev."
        );
        click(cx, o.window, "dialog-cancel");
        assert!(present(cx, o.window, "compare-view"));
        click(cx, o.window, "compare-keep-A");
        click(cx, o.window, "dialog-confirm");
        wait_until(cx, "B archived", |cx| {
            let agents = agents(cx, &o);
            cx.update(|cx| agents.read(cx).session(&b.0).unwrap().info.done)
        });
        let agents = agents(cx, &o);
        let kept = cx.update(|cx| agents.read(cx).session(&a.0).unwrap().info.clone());
        assert!(kept.attempt.is_none() && !kept.done);
        assert!(!present(cx, o.window, &format!("attempt-group-{group}")));
        assert!(!present(cx, o.window, "compare-view"));
        wait_until(cx, "B's clean worktree removed", |_| !b.2.exists());
        // Its branch stays (FR-006).
        let branches = std::process::Command::new("git")
            .args(["branch", "--list", &b.1])
            .current_dir(&a.2)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&branches.stdout).contains(&b.1));
    }
}
