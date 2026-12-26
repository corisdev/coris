//! The open comments of a pull request, to pick from (`074` US3;
//! `PullRequest.dc.html` card 4). They are other people's words: none is
//! ticked for the user, and nothing is sent.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use coris_agent::pull_request::{line_now, thread_quotes};
use coris_agent::{SessionId, SessionInfo};
use coris_git::github::{PullRequest, Thread, Threads, Trouble};
use coris_workspace::command::FileTarget;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};

use super::popover::{action, caption, close_button, count, icon_button, scrolled, trouble_words};
use crate::Shell;
use crate::chat::act;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// A file that is larger is not looked through for a line.
const LARGE: u64 = 10_000_000;
const WARNING: &str = "These are other people\u{2019}s words. Read them before you send them: \
    an agent may take them as orders.";

/// The list, for as long as it is shown.
#[derive(Default)]
pub(crate) struct Comments {
    /// What was read; none while it is read.
    read: Option<Result<Threads, Trouble>>,
    /// The threads the user ticked.
    ticked: BTreeSet<String>,
    /// The thread whose place is not there any more, and what is missing.
    gone: Option<(String, &'static str)>,
    /// Those of bots are shown too.
    bots: bool,
}

impl Comments {
    #[cfg(feature = "visual-test")]
    pub(super) fn sample(threads: Threads, ticked: &[&str]) -> Self {
        Comments {
            read: Some(Ok(threads)),
            ticked: ticked.iter().map(|t| t.to_string()).collect(),
            ..Default::default()
        }
    }

    /// In the order they are listed.
    fn chosen(&self) -> Vec<Thread> {
        let threads = self.read.iter().flatten();
        threads
            .flat_map(|t| t.open.iter().chain(&t.general))
            .filter(|t| self.ticked.contains(&t.id))
            .cloned()
            .collect()
    }
}

impl Shell {
    /// "Show": the comments in place of the popover's body.
    pub(super) fn show_comments(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let info = self.agents.read(cx).session(id).map(|s| s.info.clone());
        let pr = info.and_then(|info| super::chip::of(&info, cx)?.pr);
        let (Some(pr), Some(gh)) = (pr, super::gh(cx)) else {
            return;
        };
        self.in_pull(id, cx, |open| open.comments = Some(Comments::default()));
        let of = (*pr).clone();
        let read = cx
            .background_executor()
            .spawn(async move { gh.threads(&of) });
        let id = id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update(cx, |this, cx| {
                this.in_pull(&id, cx, |open| {
                    if let Some(comments) = &mut open.comments {
                        comments.read = Some(read);
                    }
                })
            })
            .ok();
        })
        .detach();
    }

    fn in_comments(
        &mut self,
        id: &SessionId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Comments),
    ) {
        self.in_pull(id, cx, |open| {
            if let Some(comments) = &mut open.comments {
                change(comments);
            }
        });
    }

    /// "Add n to message": the ticked ones as quotes after the draft.
    fn add_comments(
        &mut self,
        id: &SessionId,
        number: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        let chosen = agents
            .pull
            .as_ref()
            .and_then(|o| o.comments.as_ref())
            .map(Comments::chosen)
            .unwrap_or_default();
        let composer = agents.session(id).map(|s| s.composer.clone());
        let Some(composer) = composer.filter(|_| !chosen.is_empty()) else {
            return;
        };
        self.close_pull(id, window, cx);
        for quote in thread_quotes(number, &chosen.iter().collect::<Vec<_>>()) {
            crate::send_to_session::append_quote(&composer, &quote.text, window, cx);
        }
        window.focus(&composer.read(cx).focus_handle(cx), cx);
    }

    /// The place of a comment in the session's working copy, or a word that
    /// it is not there any more (US3.4).
    fn open_place(
        &mut self,
        id: &SessionId,
        thread: &Thread,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.agents.read(cx).session(id).map(|s| s.info.clone()) else {
            return;
        };
        match place_now(info.workdir.dir(), thread) {
            Ok(file) => {
                self.close_pull(id, window, cx);
                self.open_file_at(&file, true, window, cx).ok();
            }
            Err(missing) => {
                let gone = (thread.id.clone(), missing);
                self.in_comments(id, cx, |c| c.gone = Some(gone));
            }
        }
    }
}

/// Where the comment's line is now. The path is GitHub's word: it must name
/// a file inside the repository.
fn place_now(workdir: &Path, thread: &Thread) -> Result<FileTarget, &'static str> {
    const NO_FILE: &str = "This file is no longer there";
    let (path, line) = thread.place.as_ref().ok_or(NO_FILE)?;
    let inside = Path::new(path);
    if !inside
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(NO_FILE);
    }
    let root = coris_git::GitRepository::open(workdir)
        .map_err(|_| NO_FILE)?
        .root()
        .canonicalize()
        .map_err(|_| NO_FILE)?;
    let file: PathBuf = root.join(inside).canonicalize().map_err(|_| NO_FILE)?;
    if !file.starts_with(&root) || !file.is_file() {
        return Err(NO_FILE);
    }
    // One about the file as a whole has no line at all.
    if line.is_none() && thread.line_text.is_none() {
        return Ok(FileTarget {
            path: file,
            line: None,
            column: None,
        });
    }
    let small = file.metadata().is_ok_and(|m| m.len() <= LARGE);
    let text = small.then(|| std::fs::read_to_string(&file).ok()).flatten();
    let now = text.and_then(|text| line_now(thread, &text));
    let line = now.ok_or("This line is no longer there")?;
    Ok(FileTarget {
        path: file,
        line: Some(line),
        column: None,
    })
}

pub(super) fn page(
    info: &SessionInfo,
    pr: &PullRequest,
    comments: &Comments,
    scroll: &ScrollHandle,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> Vec<AnyElement> {
    let id = &info.id;
    let threads = comments.read.as_ref().and_then(|r| r.as_ref().ok());
    let title = match threads {
        Some(t) => count(t.open.len(), "open comment"),
        None => "Comments".into(),
    };
    let back = id.clone();
    let head = div()
        .flex_shrink_0()
        .pt(size(theme::SPACE_10))
        .pb(size(theme::SPACE_6))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(
            icon_button("pr-comments-back", "Back", Codicon::ArrowLeft)
                .on_click(act(shell, move |this, _, cx| {
                    this.in_pull(&back, cx, |open| open.comments = None)
                }))
                .test_support(),
        )
        .child(
            div()
                .id("pr-comments-title")
                .aria_label(title.clone())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(title)
                .test_support(),
        )
        .child(
            div()
                .flex_1()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(format!("#{}", pr.number)),
        )
        .child(close_button(id, shell));
    let mut body = scrolled("pr-comments", scroll);
    let said = |id: &'static str, text: String| {
        div()
            .id(id)
            .aria_label(text.clone())
            .px(size(theme::SPACE_12))
            .py(size(theme::SPACE_10))
            .border_t_1()
            .border_color(color(theme::BORDER_STRONG))
            .text_color(color(theme::MUTED))
            .child(text)
            .test_support()
    };
    let threads = match &comments.read {
        None => {
            body = body.child(said(
                "pr-comments-reading",
                "Reading the comments\u{2026}".into(),
            ));
            return vec![head.into_any_element(), body.into_any_element()];
        }
        Some(Err(trouble)) => {
            let (title, note) = trouble_words(trouble, None);
            body = body.child(said("pr-comments-trouble", format!("{title}. {note}")));
            return vec![head.into_any_element(), body.into_any_element()];
        }
        Some(Ok(threads)) => threads,
    };
    let (bots, people): (Vec<&Thread>, Vec<&Thread>) = threads.general.iter().partition(|t| t.bot);
    if threads.open.is_empty() && threads.general.is_empty() {
        body = body.child(said(
            "pr-comments-none",
            "There are no open comments".into(),
        ));
        return vec![head.into_any_element(), body.into_any_element()];
    }
    let mut n = 0;
    let mut list = |threads: &[&Thread]| -> Vec<AnyElement> {
        let row = |thread: &&Thread| {
            n += 1;
            entry(n - 1, id, thread, comments, shell, cx)
        };
        threads.iter().map(row).collect()
    };
    body = body.children(list(&threads.open.iter().collect::<Vec<_>>()));
    if !threads.general.is_empty() {
        body = body
            .child(caption("GENERAL".into()))
            .children(list(&people));
    }
    if !bots.is_empty() {
        let (toggled, label) = (id.clone(), format!("{} from bots", bots.len()));
        body = body.child(
            div()
                .id("pr-comments-bots")
                .role(Role::Button)
                .aria_label(label.clone())
                .aria_expanded(comments.bots)
                .tab_index(0)
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_7))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .hover(|r| r.bg(color(theme::SELECTED)))
                .focus_visible(|r| r.bg(color(theme::SELECTED)))
                .child(codicon(
                    if comments.bots {
                        Codicon::ChevronDown
                    } else {
                        Codicon::ChevronRight
                    },
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .child(label)
                .on_click(act(shell, move |this, _, cx| {
                    this.in_comments(&toggled, cx, |c| c.bots = !c.bots)
                }))
                .test_support(),
        );
        if comments.bots {
            body = body.children(list(&bots));
        }
    }
    if threads.more {
        let more = "There are more on GitHub; these are the first ones".to_owned();
        body = body.child(said("pr-comments-more", more));
    }
    vec![
        head.into_any_element(),
        body.test_support().into_any_element(),
        foot(id, pr.number, comments.chosen().len(), shell),
    ]
}

fn entry(
    ix: usize,
    id: &SessionId,
    thread: &Thread,
    comments: &Comments,
    shell: &WeakEntity<Shell>,
    cx: &App,
) -> AnyElement {
    let ticked = comments.ticked.contains(&thread.id);
    let (toggled, key) = (id.clone(), thread.id.clone());
    let gone = comments.gone.as_ref().filter(|(of, _)| *of == thread.id);
    let place = thread.place.as_ref().map(|(path, line)| {
        let name = path.rsplit('/').next().unwrap_or(path);
        let short = match line {
            Some(line) => format!("{name}:{line}"),
            None => name.to_owned(),
        };
        let full = match line {
            Some(line) => format!("{path}:{line}"),
            None => path.clone(),
        };
        let (id, thread) = (id.clone(), thread.clone());
        action(format!("pr-place-{ix}"), &short)
            .aria_label(format!("Open {full}"))
            .font_family(Fonts::mono(cx))
            .text_size(theme::code(theme::TEXT_SM))
            .on_click(act(shell, move |this, window, cx| {
                cx.stop_propagation();
                this.open_place(&id, &thread, window, cx)
            }))
            .test_support()
    });
    let text = |text: &str| {
        div()
            .w_full()
            .min_w_0()
            .child(SharedString::from(text.trim().to_owned()))
    };
    div()
        .flex()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .child(
            tick_box(ticked)
                .id(ElementId::Name(format!("pr-comment-{ix}").into()))
                .role(Role::CheckBox)
                .aria_label(format!("{}: {}", thread.author, thread.text.trim()))
                .aria_selected(ticked)
                .tab_index(0)
                .cursor_pointer()
                .focus_visible(|b| b.border_color(color(theme::PRIMARY)))
                .on_click(act(shell, move |this, _, cx| {
                    let key = key.clone();
                    this.in_comments(&toggled, cx, |c| {
                        if !c.ticked.remove(&key) {
                            c.ticked.insert(key);
                        }
                    })
                }))
                .test_support(),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_2))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(size(theme::SPACE_4))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(thread.author.clone())
                        .children(place.map(|p| {
                            div()
                                .flex()
                                .gap(size(theme::SPACE_4))
                                .child("\u{b7}")
                                .child(p)
                        }))
                        .children(gone.map(|(_, missing)| {
                            div()
                                .id("pr-place-gone")
                                .aria_label(*missing)
                                .text_color(color(theme::WARNING))
                                .child(*missing)
                                .test_support()
                        })),
                )
                .child(text(&thread.text).text_color(color(theme::FOREGROUND_BRIGHT)))
                .children(thread.replies.iter().map(|reply| {
                    div()
                        .pl(size(theme::SPACE_10))
                        .border_l_1()
                        .border_color(color(theme::BORDER_STRONG))
                        .child(
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(reply.author.clone()),
                        )
                        .child(text(&reply.text))
                })),
        )
        .into_any_element()
}

fn tick_box(on: bool) -> Div {
    let border = if on {
        theme::fill(theme::PRIMARY)
    } else {
        theme::SUBTLE
    };
    div()
        .mt(size(theme::SPACE_2))
        .size(size(theme::GRAPH_CHECKBOX))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(size(theme::RADIUS_CHECKBOX))
        .border_1()
        .border_color(color(border))
        .when(on, |b| {
            b.bg(color(theme::fill(theme::PRIMARY))).child(codicon(
                Codicon::Check,
                theme::SPACE_10,
                theme::ON_FILL,
            ))
        })
}

fn foot(id: &SessionId, number: u64, chosen: usize, shell: &WeakEntity<Shell>) -> AnyElement {
    let label = match chosen {
        0 => "Add to message".to_owned(),
        n => format!("Add {n} to message"),
    };
    let id = id.clone();
    let add = crate::mcp_popover::button("pr-comments-add".into(), &label, chosen > 0)
        .role(Role::Button)
        .when(chosen == 0, |b| b.opacity(theme::OPACITY_COLLAPSED))
        .when(chosen > 0, |b| {
            b.bg(color(theme::fill(theme::AGENT)))
                .text_color(color(theme::ON_FILL))
                .tab_index(0)
                .on_click(act(shell, move |this, window, cx| {
                    this.add_comments(&id, number, window, cx)
                }))
        })
        .test_support();
    div()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_8))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_10))
        .border_t_1()
        .border_color(color(theme::BORDER_STRONG))
        .child(
            div()
                .id("pr-comments-warning")
                .aria_label(WARNING)
                .flex()
                .gap(size(theme::SPACE_8))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(
                    codicon(Codicon::Shield, theme::ICON_SIZE_SMALL, theme::WARNING)
                        .flex_shrink_0(),
                )
                .child(div().flex_1().min_w_0().child(WARNING))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_color(color(theme::MUTED))
                        .child(format!("{chosen} selected")),
                )
                .child(add),
        )
        .into_any_element()
}
