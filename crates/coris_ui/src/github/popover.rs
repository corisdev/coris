//! What the pull request's chip opens (`074` US1.3, 1.4, US2;
//! `PullRequest.dc.html` cards 2 and 14). It is drawn from what was read
//! last; the only thing it reads itself is the end of a log.

use std::collections::HashMap;
use std::path::PathBuf;

use coris_agent::pull_request::check_message;
use coris_agent::{Attachment, SessionId, SessionInfo};
use coris_git::github::{Check, CheckState, Decision, PrState, PullRequest, Trouble};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement as _, MouseButton, ParentElement as _, Role, ScrollHandle,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    WeakEntity, Window, div,
};

use super::comments::Comments;
use super::{Shown, chip};
use crate::Shell;
use crate::agent_sessions::{AgentSessions, duration_text};
use crate::chat::{act, link};
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::worktree_run::ago;

const WIDTH: f32 = 380.;
/// Names a line that stands for several.
const NAMED: usize = 3;

/// The popover of one session, while it is open.
pub struct Open {
    pub(super) session: SessionId,
    focus: FocusHandle,
    /// Who gets the keys back.
    back: FocusHandle,
    /// "6 passed" is open.
    pub(super) passed: bool,
    /// The failed check whose log is read.
    adding: Option<Check>,
    /// Shown in place of the body.
    pub(super) comments: Option<Comments>,
    scroll: ScrollHandle,
    pub(super) agents: Entity<AgentSessions>,
    pub(super) git: Entity<crate::git_panel::GitPanel>,
    /// The session's working copy, as the git panel names it.
    pub(super) root: Option<PathBuf>,
}

impl Open {
    pub(crate) fn is_of(&self, id: &SessionId) -> bool {
        self.session == *id
    }
}

impl Shell {
    /// Opens the popover of `id`, which takes the keys and gives them to
    /// `back` when it closes.
    pub(crate) fn open_pull(
        &mut self,
        id: &SessionId,
        back: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let (agents, git) = (self.agents.clone(), self.git.clone());
        self.agents.update(cx, |a, cx| {
            let session = a.session_mut(id);
            let root = session.and_then(|session| {
                // The user looks at it now.
                session.pull_waits = false;
                std::fs::canonicalize(session.info.workdir.dir()).ok()
            });
            a.pull = Some(Open {
                session: id.clone(),
                focus,
                back,
                passed: false,
                adding: None,
                comments: None,
                scroll: ScrollHandle::new(),
                agents,
                git,
                root,
            });
            cx.notify();
        });
    }

    /// The chip of a row in the sidebar: the session, and its popover.
    pub(crate) fn open_pull_of_row(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_session(id, window, cx);
        let composer = self.agents.read(cx).session(id).map(|s| s.composer.clone());
        if let Some(composer) = composer {
            let back = composer.read(cx).focus_handle(cx);
            self.open_pull(id, back, window, cx);
        }
    }

    /// Closes the popover of `id`, if it is open.
    pub(crate) fn close_pull(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self.agents.update(cx, |a, cx| {
            cx.notify();
            a.pull.take_if(|o| o.session == *id)
        });
        if let Some(open) = &open
            && (open.focus.contains_focused(window, cx) || window.focused(cx).is_none())
        {
            window.focus(&open.back, cx);
        }
        let session = self.agents.read(cx).session(id).filter(|_| open.is_some());
        if let Some(dir) = session.map(|s| s.info.workdir.dir().to_path_buf()) {
            super::forget_refusal(&dir, cx);
        }
        open.is_some()
    }

    /// Whether the popover of `id` has the keys.
    pub(crate) fn pull_has_keys(
        &self,
        id: &SessionId,
        window: &Window,
        cx: &Context<Self>,
    ) -> bool {
        let open = self.agents.read(cx).pull.as_ref();
        open.is_some_and(|o| o.session == *id && o.focus.contains_focused(window, cx))
    }

    pub(super) fn in_pull(
        &mut self,
        id: &SessionId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Open),
    ) {
        self.agents.update(cx, |a, cx| {
            if let Some(open) = a.pull.as_mut().filter(|o| o.session == *id) {
                change(open);
                cx.notify();
            }
        });
    }

    /// "Add to message" of a failed check: its log is read, then all of it
    /// is put in the message box. Nothing is sent (FR-007).
    pub(super) fn add_check(
        &mut self,
        id: &SessionId,
        pr: &PullRequest,
        check: &Check,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gh = super::gh(cx).filter(|_| check.log.is_some());
        let Some(gh) = gh else {
            let (text, attachments) = check_message(pr.number, &[(check, None)]);
            return self.put_in_message(id, &text, attachments, window, cx);
        };
        self.in_pull(id, cx, |open| open.adding = Some(check.clone()));
        let (of, asked) = (pr.clone(), check.clone());
        let read = cx
            .background_executor()
            .spawn(async move { (gh.log(&of, &asked).ok(), of, asked) });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let (log, pr, check) = read.await;
            this.update_in(cx, |this, window, cx| {
                // The user closed it, or asked for another one, meanwhile.
                let open = this.agents.read(cx).pull.as_ref();
                if open.is_some_and(|o| o.session == id && o.adding.as_ref() == Some(&check)) {
                    let (text, attachments) = check_message(pr.number, &[(&check, log.as_ref())]);
                    this.put_in_message(&id, &text, attachments, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts `text` after the draft and gives the message box the keys.
    pub(super) fn put_in_message(
        &mut self,
        id: &SessionId,
        text: &str,
        attachments: Vec<Attachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_pull(id, window, cx);
        let composer = self.agents.update(cx, |a, cx| {
            a.attach(id, attachments, cx);
            a.session(id).map(|s| s.composer.clone())
        });
        if let Some(composer) = composer {
            composer.update(cx, |c, cx| {
                crate::session_messages::append(c, text, window, cx);
                window.focus(&c.focus_handle(cx), cx);
            });
        }
    }
}

/// A press that does something, reached with Tab.
pub(super) fn action(id: impl Into<SharedString>, label: &str) -> Stateful<Div> {
    link(ElementId::Name(id.into()), label.to_owned())
        .role(Role::Button)
        .aria_label(label.to_owned())
        .tab_index(0)
        .flex_shrink_0()
        .whitespace_nowrap()
        .rounded(size(theme::RADIUS_CHIP))
        .hover(|a| a.underline())
        .focus_visible(|a| a.bg(color(theme::SELECTED)))
}

pub(super) fn icon_button(id: &'static str, label: &'static str, icon: Codicon) -> Stateful<Div> {
    crate::git_panel::icon_button(
        id.into(),
        label,
        codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED),
    )
    .tab_index(0)
    .focus_visible(|b| b.bg(color(theme::BORDER_STRONG)))
}

/// A section's first line, in capitals.
pub(super) fn caption(text: String) -> Div {
    div()
        .px(size(theme::SPACE_12))
        .pt(size(theme::SPACE_8))
        .pb(size(theme::SPACE_2))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

/// Two lines beside an icon; the second is a note.
pub(super) fn lines(title: String, note: Option<String>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(title),
        )
        .children(note.map(|note| {
            div()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(note)
        }))
}

fn row(id: String, icon: Option<AnyElement>, title: String, note: Option<String>) -> Stateful<Div> {
    let spoken = match &note {
        Some(note) => format!("{title}. {note}"),
        None => title.clone(),
    };
    div()
        .id(ElementId::Name(id.into()))
        .aria_label(spoken)
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_7))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .children(icon)
        .child(lines(title, note))
}

fn glyph(icon: Codicon, token: u32) -> AnyElement {
    codicon(icon, theme::ICON_SIZE_SMALL, token)
        .flex_shrink_0()
        .into_any_element()
}

/// "2 files", "1 reviewer".
pub(super) fn count(n: usize, of: &str) -> String {
    format!("{n} {of}{}", if n == 1 { "" } else { "s" })
}

/// Since `at`, in Unix milliseconds, until `to`.
fn span(at: Option<u64>, to: u64) -> Option<String> {
    let secs = to.checked_sub(at?)? / 1000;
    Some(duration_text(secs))
}

/// What a failed read says, and what can be done.
pub(super) fn trouble_words(trouble: &Trouble, pr: Option<&PullRequest>) -> (String, String) {
    let last = pr.map(|pr| format!("{}, as shown here", chip::last_read(pr)));
    let last = last.unwrap_or_else(|| "Coris tries again by itself".into());
    match trouble {
        Trouble::NoGh => (
            "See checks and reviews here".into(),
            "Install GitHub\u{2019}s own tool, gh, and sign in".into(),
        ),
        Trouble::NotSignedIn { .. } => (
            "gh is not signed in".into(),
            "Run gh auth login in a terminal".into(),
        ),
        Trouble::Offline => ("GitHub could not be reached".into(), last),
        Trouble::Limit { .. } => ("GitHub asks to wait before the next read".into(), last),
        Trouble::Failed(line) => ("GitHub could not be read".into(), line.clone()),
    }
}

/// The press that helps against `trouble`.
pub(super) fn trouble_action(
    id: &'static str,
    trouble: &Trouble,
    shell: &WeakEntity<Shell>,
) -> Option<Stateful<Div>> {
    match trouble {
        Trouble::NoGh => {
            Some(action(id, "How").on_click(|_, _, cx| cx.open_url("https://cli.github.com")))
        }
        Trouble::NotSignedIn { host } => {
            let command = format!("gh auth login --hostname {host}");
            Some(
                action(id, "Open terminal").on_click(act(shell, move |this, window, cx| {
                    this.type_at_prompt(command.clone(), window, cx)
                })),
            )
        }
        _ => None,
    }
}

/// The popover over the chat of `info`, while it is open there.
pub(crate) fn popover(
    agents: &Entity<AgentSessions>,
    info: &SessionInfo,
    cx: &mut Context<Shell>,
) -> Option<AnyElement> {
    let shown = chip::of(info, cx)?;
    let pr = shown.pr.clone()?;
    let shell = cx.entity().downgrade();
    let open = agents.read(cx).pull.as_ref();
    let open = open.filter(|o| o.session == info.id)?;
    let content = match &open.comments {
        Some(comments) => super::comments::page(info, &pr, comments, &open.scroll, &shell, cx),
        None => page(info, &shown, &pr, open, &shell, cx),
    };
    let (focus, id) = (open.focus.clone(), info.id.clone());
    let panel = div()
        .id("pr-popover")
        .role(Role::Dialog)
        .aria_label(format!("Pull request {}", pr.number))
        .track_focus(&focus)
        .max_w_full()
        .max_h_full()
        .w(theme::column(WIDTH))
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::ELEVATED))
        .shadow_lg()
        .occlude()
        .overflow_hidden()
        .text_size(theme::text(theme::TEXT_BASE))
        .text_color(color(theme::FOREGROUND))
        .children(content)
        .test_support();
    Some(
        div()
            .absolute()
            .inset_0()
            .pt(size(theme::SPACE_24 * 2.))
            .pb(size(theme::SPACE_12))
            .px(size(theme::SPACE_24))
            .flex()
            .flex_col()
            .items_center()
            .child(
                // A press beside it closes it.
                div()
                    .id("pr-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.close_pull(&id, window, cx);
                        }),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .max_w(theme::chat_width())
                    .flex()
                    .justify_end()
                    .items_start()
                    .child(panel),
            )
            .into_any_element(),
    )
}

/// The part that scrolls between a page's first and last line.
pub(super) fn scrolled(id: &'static str, scroll: &ScrollHandle) -> Stateful<Div> {
    div()
        .id(id)
        .min_h_0()
        .flex_initial()
        .flex()
        .flex_col()
        .overflow_y_scroll()
        .track_scroll(scroll)
}

/// The × at the end of a page's first line.
pub(super) fn close_button(id: &SessionId, shell: &WeakEntity<Shell>) -> AnyElement {
    let id = id.clone();
    icon_button("pr-close", "Close", Codicon::Close)
        .on_click(act(shell, move |this, window, cx| {
            this.close_pull(&id, window, cx);
        }))
        .test_support()
        .into_any_element()
}

fn page(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    open: &Open,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let id = &info.id;
    let into = format!("{} into {}", pr.head.branch, pr.base);
    let head = div()
        .flex_shrink_0()
        .pt(size(theme::SPACE_10))
        .pb(size(theme::SPACE_6))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(format!("#{}", pr.number)),
        )
        .child(
            div()
                .id("pr-branches")
                .aria_label(into.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(into)
                .test_support(),
        )
        .child(close_button(id, shell));

    let secs = |at: u64| (at / 1000) as i64;
    let since = |word: &str| format!("{word} {}", ago(secs(pr.ended_at.unwrap_or(pr.opened_at))));
    let age = match pr.state {
        PrState::Merged => since("merged"),
        PrState::Closed => since("closed"),
        PrState::Open | PrState::Draft => {
            let ago = ago(secs(pr.opened_at));
            let age = match ago.strip_suffix(" ago") {
                Some(long) => format!("open for {long}"),
                None => "opened just now".into(),
            };
            match pr.state {
                PrState::Draft => format!("draft \u{b7} {age}"),
                _ => age,
            }
        }
    };
    let size_of = format!(
        "{} \u{b7} +{} \u{2212}{} \u{b7} {age}",
        count(pr.files as usize, "file"),
        pr.additions,
        pr.deletions
    );
    let mut body = scrolled("pr-body", &open.scroll)
        .child(row("pr-title".into(), None, pr.title.clone(), Some(size_of)).test_support());
    if let Some(on) = super::switches::on_line(pr) {
        body = body.child(
            div()
                .id("pr-merge-on")
                .aria_label(on.clone())
                .px(size(theme::SPACE_12))
                .pb(size(theme::SPACE_7))
                .flex()
                .items_start()
                .gap(size(theme::SPACE_10))
                .child(glyph(Codicon::GitMerge, theme::PURPLE))
                .child(div().min_w_0().child(on))
                .test_support(),
        );
    }
    if let Some(trouble) = &shown.trouble {
        let (title, note) = trouble_words(trouble, Some(pr));
        let icon = glyph(Codicon::Warning, theme::WARNING);
        let help = trouble_action("pr-trouble-action", trouble, shell);
        body = body.child(
            row("pr-trouble".into(), Some(icon), title, Some(note))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .children(help.map(|h| h.test_support()))
                .test_support(),
        );
    }
    if pr.is_open() {
        body = checks(body, id, pr, open, shell);
        body = body
            .child(caption("REVIEW".into()))
            .child(review(id, pr, shell))
            .children(super::switches::switches(info, shown, pr, open, shell, cx));
    }
    vec![
        head.into_any_element(),
        body.test_support().into_any_element(),
        foot(info, shown, pr, shell),
    ]
}

/// Failed checks first, then running ones, then one line for the rest.
fn checks(
    mut body: Stateful<Div>,
    id: &SessionId,
    pr: &PullRequest,
    open: &Open,
    shell: &WeakEntity<Shell>,
) -> Stateful<Div> {
    if pr.checks.is_empty() {
        return body;
    }
    let failed = pr.count(CheckState::Failed);
    body = body.child(caption(match failed {
        0 => "CHECKS".into(),
        n => format!("CHECKS \u{b7} {n} FAILED"),
    }));
    let now = coris_agent::now_millis();
    // Checks of different workflows can share a name; the keys stay with
    // the same one when others come and go.
    let mut same: HashMap<String, usize> = HashMap::new();
    for check in &pr.checks {
        let n = same.entry(check.name.clone()).or_default();
        *n += 1;
        let key = match *n {
            1 => check.name.clone(),
            n => format!("{}-{n}", check.name),
        };
        let took = span(check.started_at, check.ended_at.unwrap_or(now));
        // To the minute: this one is drawn while it goes on.
        let running = took.as_deref().map(|t| match t.rsplit_once(' ') {
            Some((minutes, _)) => minutes,
            None => t,
        });
        let (icon, note) = match check.state {
            CheckState::Failed if check.cancelled => (
                glyph(Codicon::CircleSlash, theme::DANGER),
                took.map_or("Cancelled".into(), |t| format!("Cancelled after {t}")),
            ),
            CheckState::Failed => (
                glyph(Codicon::Error, theme::DANGER),
                took.map_or("Failed".into(), |t| format!("Failed after {t}")),
            ),
            CheckState::Running => (
                crate::widgets::spinning(
                    codicon(Codicon::Loading, theme::ICON_SIZE_SMALL, theme::WARNING),
                    "pr-check-running",
                ),
                running.map_or("Running".into(), |t| format!("Running \u{b7} {t}")),
            ),
            CheckState::Waiting => (
                glyph(Codicon::CircleLarge, theme::MUTED),
                "Waiting to start".into(),
            ),
            CheckState::Passed | CheckState::Skipped => continue,
        };
        let add = (check.state == CheckState::Failed).then(|| {
            let reading = open.adding.as_ref() == Some(check);
            let (id, pr, check) = (id.clone(), pr.clone(), check.clone());
            let button = match reading {
                true => action(format!("pr-add-{key}"), "Reading the log\u{2026}")
                    .text_color(color(theme::MUTED)),
                false => action(format!("pr-add-{key}"), "Add to message")
                    .on_click(act(shell, move |this, window, cx| {
                        this.add_check(&id, &pr, &check, window, cx)
                    })),
            };
            button.test_support()
        });
        body = body.child(
            row(
                format!("pr-check-{key}"),
                Some(icon),
                check.name.clone(),
                Some(note),
            )
            .children(add)
            .test_support(),
        );
    }
    let of = |state| pr.checks.iter().filter(move |c| c.state == state);
    let (passed, skipped) = (pr.count(CheckState::Passed), pr.count(CheckState::Skipped));
    if passed + skipped == 0 {
        return body;
    }
    let title = match (passed, skipped) {
        (n, 0) => format!("{n} passed"),
        (0, n) => format!("{n} skipped"),
        (n, m) => format!("{n} passed \u{b7} {m} skipped"),
    };
    let names: Vec<&str> = of(CheckState::Passed)
        .chain(of(CheckState::Skipped))
        .map(|c| c.name.as_str())
        .collect();
    let mut note = names[..names.len().min(NAMED)].join(", ");
    if names.len() > NAMED {
        note.push_str(&format!(" and {} more", names.len() - NAMED));
    }
    let icon = match passed {
        0 => glyph(Codicon::CircleSlash, theme::MUTED),
        _ => glyph(Codicon::Check, theme::SUCCESS),
    };
    let toggled = id.clone();
    body = body.child(
        row(
            "pr-passed".into(),
            Some(icon),
            title,
            (!open.passed).then_some(note),
        )
        .role(Role::Button)
        .aria_expanded(open.passed)
        .tab_index(0)
        .cursor_pointer()
        .hover(|r| r.bg(color(theme::SELECTED)))
        .focus_visible(|r| r.bg(color(theme::SELECTED)))
        .child(glyph(
            if open.passed {
                Codicon::ChevronUp
            } else {
                Codicon::ChevronDown
            },
            theme::MUTED,
        ))
        .on_click(act(shell, move |this, _, cx| {
            this.in_pull(&toggled, cx, |open| open.passed = !open.passed)
        }))
        .test_support(),
    );
    if open.passed {
        let line = |name: &str, skipped: bool| {
            div().truncate().child(name.to_owned()).when(skipped, |l| {
                l.text_color(color(theme::MUTED)).child(" \u{b7} skipped")
            })
        };
        body = body.child(
            div()
                .id("pr-passed-names")
                .aria_label(names.join(", "))
                .pl(size(
                    theme::SPACE_12 + theme::ICON_SIZE_SMALL + theme::SPACE_10,
                ))
                .pr(size(theme::SPACE_12))
                .pb(size(theme::SPACE_8))
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_4))
                .text_size(theme::text(theme::TEXT_SM))
                .children(of(CheckState::Passed).map(|c| line(&c.name, false)))
                .children(of(CheckState::Skipped).map(|c| line(&c.name, true)))
                .test_support(),
        );
    }
    body
}

fn review(id: &SessionId, pr: &PullRequest, shell: &WeakEntity<Shell>) -> AnyElement {
    let review = &pr.review;
    let (icon, token, title) = match review.decision {
        Decision::ChangesRequested => (
            Codicon::CommentUnresolved,
            theme::AGENT,
            "Changes requested",
        ),
        Decision::Approved => (Codicon::Check, theme::SUCCESS, "Approved"),
        Decision::Required => (Codicon::Comment, theme::MUTED, "Waits for a review"),
        Decision::None if review.open_threads > 0 => {
            (Codicon::CommentUnresolved, theme::AGENT, "Open comments")
        }
        Decision::None => (Codicon::Comment, theme::MUTED, "No review yet"),
    };
    let mut note = Vec::new();
    if review.reviewers > 0 {
        note.push(count(review.reviewers, "reviewer"));
    }
    if review.open_threads > 0 {
        note.push(count(review.open_threads, "open comment"));
    }
    let note = (!note.is_empty()).then(|| note.join(" \u{b7} "));
    let id = id.clone();
    row(
        "pr-review".into(),
        Some(glyph(icon, token)),
        title.into(),
        note,
    )
    .child(
        action("pr-comments-show", "Show")
            .aria_label("Show the comments")
            .on_click(act(shell, move |this, window, cx| {
                this.show_comments(&id, window, cx)
            }))
            .test_support(),
    )
    .test_support()
    .into_any_element()
}

fn foot(
    info: &SessionInfo,
    shown: &Shown,
    pr: &PullRequest,
    shell: &WeakEntity<Shell>,
) -> AnyElement {
    let secs = coris_agent::now_millis().saturating_sub(pr.read_at) / 1000;
    let updated = match secs {
        _ if shown.checking => "Checking\u{2026}".to_owned(),
        0..5 => "Updated just now".into(),
        5..60 => format!("Updated {secs} s ago"),
        _ => format!("Updated {}", ago((pr.read_at / 1000) as i64)),
    };
    let root = info.workdir.dir().to_path_buf();
    let url = pr.url.clone();
    div()
        .flex_shrink_0()
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .child(
            div()
                .id("pr-updated")
                .aria_label(updated.clone())
                .min_w_0()
                .truncate()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(updated)
                .test_support(),
        )
        .child(
            icon_button("pr-check-now", "Check now", Codicon::Refresh)
                .on_click(act(shell, move |_, _, cx| {
                    let root = root.clone();
                    cx.defer(move |cx| super::check_now(&root, cx));
                }))
                .test_support(),
        )
        .child(div().flex_1())
        // The address is GitHub's word: only a web page is opened.
        .when(url.starts_with("https://"), |f| {
            f.child(
                action("pr-open", "Open on GitHub")
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .test_support(),
            )
        })
        .into_any_element()
}
