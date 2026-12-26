//! The session header's "⋯" menu: rename, copy, export, clear, compact, archive.
//!
//! The logic lives in `coris_agent` (`to_markdown`, `before_clear_copy`) and
//! in `AgentSessions` (rename, clear); this file draws the menu and forwards
//! the choices.

use std::rc::Rc;

use coris_agent::{OutgoingMessage, SessionId, SessionInfo};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, ClickEvent, ClipboardItem, Context, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, deferred, div,
};

use crate::Shell;
use crate::composer::ComposerMenu;
use crate::dialog::{self, Destructive};
use crate::graph_view::menu_item;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// What the menu offers, in the order of `contracts/ui.md`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Rename,
    Copy,
    Export,
    /// The agent's last answer (`089` US1).
    Send,
    Fork,
    Clear,
    Compact,
    /// Of the parts of a split (`090`).
    SendResults,
    StopParts,
    ArchiveParts,
    /// A worktree session's branch (`031` US2.1).
    CreatePullRequest,
    Archive,
    Delete,
}

impl Item {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Item::Rename => "Rename\u{2026}",
            Item::Copy => "Copy transcript",
            Item::Export => "Export as Markdown\u{2026}",
            Item::Send => "Send to Session\u{2026}",
            Item::Fork => "Fork session\u{2026}",
            Item::Clear => "Clear conversation\u{2026}",
            Item::Compact => "Compact conversation",
            Item::SendResults => "Send Results Now",
            Item::StopParts => "Stop All Parts",
            Item::ArchiveParts => "Archive Parts\u{2026}",
            Item::CreatePullRequest => "Create Pull Request\u{2026}",
            Item::Archive => "Archive session",
            Item::Delete => "Delete session",
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Item::Rename => "session-menu-rename",
            Item::Copy => "session-menu-copy",
            Item::Export => "session-menu-export",
            Item::Send => "session-menu-send",
            Item::Fork => "session-menu-fork",
            Item::Clear => "session-menu-clear",
            Item::Compact => "session-menu-compact",
            Item::SendResults => "session-menu-send-results",
            Item::StopParts => "session-menu-stop-parts",
            Item::ArchiveParts => "session-menu-archive-parts",
            Item::CreatePullRequest => "session-menu-pull-request",
            Item::Archive => "session-menu-archive",
            Item::Delete => "session-menu-delete",
        }
    }
}

/// The items for a session: a read-only copy offers only Copy, Export and
/// Delete; Compact only with a `compact` command (FR-016); Fork session…
/// only with a checkpoint to start from (`064` US4.7). `parts` is what the
/// parts of its split offer.
pub(crate) fn items(info: &SessionInfo, forkable: bool, parts: &[Item]) -> Vec<Vec<Item>> {
    if info.read_only {
        return vec![vec![Item::Copy, Item::Export, Item::Delete]];
    }
    let mut groups = vec![vec![Item::Rename, Item::Copy, Item::Export, Item::Send]];
    let mut conversation = Vec::new();
    if forkable {
        conversation.push(Item::Fork);
    }
    conversation.push(Item::Clear);
    if info.commands.iter().any(|c| c.name == "compact") {
        conversation.push(Item::Compact);
    }
    groups.push(conversation);
    if !parts.is_empty() {
        groups.push(parts.to_vec());
    }
    if matches!(info.workdir, coris_agent::SessionWorkdir::Worktree { .. }) {
        groups.push(vec![Item::CreatePullRequest]);
    }
    groups.push(vec![Item::Archive]);
    groups
}

const NO_TOOLS: &str = "This agent cannot send messages to sessions. Use \u{201c}Send to Session\u{2026}\u{201d} yourself. It cannot propose a split. It can still do a part.";

/// The "⋯" button after the usage button and, when open, its popover.
pub(crate) fn button(
    info: &SessionInfo,
    menu: Option<ComposerMenu>,
    renaming: Option<&gpui_kit::Entity<InputState>>,
    can_clear: bool,
    forkable: bool,
    parts: &[Item],
    cx: &mut Context<Shell>,
) -> AnyElement {
    let open = menu == Some(ComposerMenu::Session);
    let toggle = info.id.clone();
    let popover = open.then(|| {
        let mut list = div()
            .id("session-menu")
            .absolute()
            .right_0()
            .top(size(theme::USAGE_TOP))
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::SPACE_4))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(theme::text(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND));
        if let Some(input) = renaming {
            list = list.child(
                div()
                    .p(size(theme::SPACE_8))
                    .child(Input::new(input).id("session-rename")),
            );
            return deferred(list.test_support());
        }
        for (n, group) in items(info, forkable, parts).into_iter().enumerate() {
            if n > 0 {
                list = list.child(
                    div()
                        .h(px_one())
                        .my(size(theme::SPACE_4))
                        .bg(color(theme::BORDER_STRONG)),
                );
            }
            for item in group {
                let id = info.id.clone();
                let enabled = item != Item::Clear || can_clear;
                if !enabled {
                    list = list.child(
                        div()
                            .id(item.id())
                            .aria_label(item.label())
                            .h(size(theme::MENU_ITEM_HEIGHT))
                            .px(size(theme::SPACE_10))
                            .flex()
                            .items_center()
                            .opacity(theme::DISABLED_OPACITY)
                            .child(item.label())
                            .test_support(),
                    );
                    continue;
                }
                list = list.child(
                    menu_item(item.id().into(), item.label().into(), false)
                        .aria_label(item.label())
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.run_session_item(&id, item, window, cx)
                        }))
                        .test_support(),
                );
            }
            // The agent takes no tools of Coris (`089`, card 11).
            if n == 0 && info.connected && !info.caps.sessions && !info.read_only {
                list = list.child(
                    div()
                        .id("session-menu-no-tools")
                        .aria_label(NO_TOOLS)
                        .flex()
                        .gap(size(theme::SPACE_8))
                        .py(size(theme::SPACE_4))
                        .px(size(theme::SPACE_10))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(div().pt(size(theme::SPACE_2)).child(codicon(
                            Codicon::Info,
                            theme::ICON_SIZE_SMALL,
                            theme::PRIMARY,
                        )))
                        .child(div().flex_1().min_w_0().child(NO_TOOLS))
                        .test_support(),
                );
            }
        }
        deferred(list.test_support())
    });
    div()
        .relative()
        .flex()
        .child(
            div()
                .id("session-more")
                .w(size(theme::USAGE_BUTTON_WIDTH))
                .h(theme::room(theme::USAGE_BUTTON_HEIGHT, theme::TEXT_BASE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .when(open, |b| b.bg(color(theme::ELEVATED)))
                .hover(|b| b.bg(color(theme::ELEVATED)))
                .child(codicon(
                    Codicon::Ellipsis,
                    theme::ICON_SIZE_SMALL,
                    if open {
                        theme::FOREGROUND_BRIGHT
                    } else {
                        theme::MUTED
                    },
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_composer_menu(&toggle, ComposerMenu::Session, cx)
                }))
                .test_support(),
        )
        .children(popover)
        .into_any_element()
}

fn px_one() -> gpui_kit::Pixels {
    gpui_kit::px(1.)
}

/// A file name for the export: the title without path separators.
pub(crate) fn file_name(title: &str, extension: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("{}.{extension}", clean.trim())
}

/// The newest user message with a checkpoint: where Fork session… starts.
pub(crate) fn latest_checkpoint(session: &crate::agent_sessions::SessionView) -> Option<usize> {
    let missing = |id: &String| {
        session
            .missing_checkpoints
            .as_ref()
            .is_some_and(|m| m.contains(id))
    };
    session.conversation.entries().iter().rposition(|e| {
        matches!(
            e,
            coris_agent::Entry::User {
                checkpoint: Some(c),
                ..
            } if !missing(&c.id)
        )
    })
}

/// What can be done with the parts of the split of session `id`; each only
/// when it does something (`090`).
pub(crate) fn parts_items(
    agents: &crate::agent_sessions::AgentSessions,
    id: &SessionId,
) -> Vec<Item> {
    let can = [
        (agents.can_send_results(id), Item::SendResults),
        (agents.can_stop_parts(id), Item::StopParts),
        (!agents.parts_there(id).is_empty(), Item::ArchiveParts),
    ];
    can.into_iter()
        .filter_map(|(can, item)| can.then_some(item))
        .collect()
}

impl Shell {
    pub(crate) fn run_session_item(
        &mut self,
        id: &SessionId,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match item {
            Item::Rename => self.begin_rename(id, window, cx),
            Item::Copy => {
                self.close_composer_menu(id, cx);
                if let Some(markdown) = self.agents.read(cx).transcript(id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(markdown));
                }
            }
            Item::Export => {
                self.close_composer_menu(id, cx);
                self.export_transcript(id, window, cx);
            }
            Item::Send => {
                self.close_composer_menu(id, cx);
                self.send_last_answer(id, window, cx);
            }
            Item::Fork => {
                self.close_composer_menu(id, cx);
                if let Some(ix) = self.agents.read(cx).session(id).and_then(latest_checkpoint) {
                    self.fork_from(id, crate::agent_sessions::ForkFrom::Message(ix), window, cx);
                }
            }
            Item::Clear => {
                self.close_composer_menu(id, cx);
                self.confirm_clear(id, window, cx);
            }
            Item::Compact => {
                self.close_composer_menu(id, cx);
                let id = id.clone();
                let result = self.agents.update(cx, |agents, cx| {
                    let message = OutgoingMessage {
                        text: "/compact".into(),
                        ..Default::default()
                    };
                    agents.send_message(&id, message, false, cx)
                });
                if let Err(message) = result {
                    crate::toast::show(crate::toast::Toast::error(message), window, cx);
                }
            }
            Item::SendResults => {
                self.close_composer_menu(id, cx);
                self.agents.update(cx, |a, cx| a.send_results(id, cx));
            }
            Item::StopParts => {
                self.close_composer_menu(id, cx);
                self.agents.update(cx, |a, cx| a.stop_parts(id, cx));
            }
            Item::ArchiveParts => {
                self.close_composer_menu(id, cx);
                self.archive_parts(id, window, cx);
            }
            Item::CreatePullRequest => {
                self.close_composer_menu(id, cx);
                self.session_pull_request(id, window, cx);
            }
            Item::Archive => {
                self.close_composer_menu(id, cx);
                // A worktree session cleans up first (`065` US3.2).
                let worktree = self
                    .agents
                    .read(cx)
                    .session(id)
                    .is_some_and(|s| s.info.workdir.branch().is_some());
                if worktree {
                    self.archive_session(id, window, cx);
                } else {
                    let archived = id.clone();
                    let close: crate::editing::Done = Rc::new(move |this, _, cx| {
                        this.stop_session_runs(&archived, cx);
                        this.agents.update(cx, |agents, cx| {
                            agents.close(&archived, cx);
                            // The parts go on as sessions of their own (`090`).
                            agents.forget_split(&archived, cx);
                        });
                    });
                    let lead = id.clone();
                    self.ask_about_parts(
                        id,
                        Rc::new(move |this, window, cx| {
                            let question = ("Archive", "Archive");
                            this.ask_to_close(&lead, question, close.clone(), window, cx)
                        }),
                        window,
                        cx,
                    );
                }
            }
            Item::Delete => {
                self.close_composer_menu(id, cx);
                self.agents.update(cx, |agents, cx| agents.delete(id, cx));
            }
        }
    }

    /// Create Pull Request… of a worktree session: its branch into its base,
    /// or a toast when the repository has no remote (`031` Deviations).
    fn session_pull_request(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let workdir = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.workdir.clone());
        let Some(coris_agent::SessionWorkdir::Worktree {
            project,
            worktree,
            branch,
            base,
        }) = workdir
        else {
            return;
        };
        let block = {
            let git = self.git.read(cx);
            git.repos
                .iter()
                .find(|b| b.root == worktree)
                .or_else(|| git.repos.iter().find(|b| b.root == project))
                .map(|b| (b.root.clone(), b.repo.clone()))
        };
        let Some((root, repo)) = block else {
            crate::toast::show(
                crate::toast::Toast::note("No repository is open there"),
                window,
                cx,
            );
            return;
        };
        if !repo.remotes().is_ok_and(|r| !r.is_empty()) {
            crate::toast::show(
                crate::toast::Toast::note("No remote to push to"),
                window,
                cx,
            );
            return;
        }
        self.open_pull_request(root, branch, Some(base), window, cx);
    }

    /// Rename…: the menu turns into an input holding the title; Enter keeps
    /// the name, Escape (or leaving) cancels.
    fn begin_rename(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.title.clone())
        else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        let target = id.clone();
        let subscription = cx.subscribe_in(
            &input,
            window,
            move |this, input, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => {
                    let name = input.read(cx).value().to_string();
                    this.agents.update(cx, |agents, cx| {
                        agents.rename(&target, &name, cx);
                        if let Some(s) = agents.session_mut(&target) {
                            s.renaming = None;
                            s.menu = None;
                        }
                        cx.notify();
                    });
                }
                InputEvent::Blur => {
                    this.agents.update(cx, |agents, cx| {
                        if let Some(s) = agents.session_mut(&target) {
                            s.renaming = None;
                        }
                        cx.notify();
                    });
                }
                _ => {}
            },
        );
        self.agents.update(cx, |agents, cx| {
            if let Some(s) = agents.session_mut(id) {
                s.renaming = Some((input.clone(), subscription));
            }
            cx.notify();
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    /// Export as Markdown…: a save dialog named after the title; the file
    /// is written there and nowhere else (FR-014).
    fn export_transcript(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let agents = self.agents.read(cx);
        let (Some(markdown), Some(session)) = (agents.transcript(id), agents.session(id)) else {
            return;
        };
        let start = session.info.folder.clone();
        let name = file_name(&session.info.title, "md");
        let rx = cx.prompt_for_new_path(&start, Some(&name));
        cx.spawn_in(window, async move |_, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let written = std::fs::write(&path, markdown);
                cx.update(|window, cx| {
                    if let Err(e) = written {
                        let text = format!("Could not write {}: {e}", path.display());
                        crate::toast::show(crate::toast::Toast::error(text), window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Clear conversation…: asks first (`013-dialogs`).
    pub(crate) fn confirm_clear(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agents = self.agents.read(cx);
        if !agents.can_clear(id) {
            return;
        }
        let agent = agents
            .session(id)
            .map(|s| s.info.agent_name.clone())
            .unwrap_or_default();
        let tasks = agents.ending_tasks(std::slice::from_ref(id));
        let this = cx.entity().downgrade();
        let id = id.clone();
        let on_confirm: dialog::Action = Rc::new(move |window, cx| {
            let id = id.clone();
            this.update(cx, |this, cx| this.clear_session(&id, window, cx))
                .ok();
        });
        dialog::destructive_with(
            Destructive {
                typed: None,
                title: "Clear this conversation?".into(),
                names: Vec::new(),
                consequence: format!(
                    "{agent} starts again with an empty context. Files, the branch and the worktree are kept."
                )
                .into(),
                confirm: "Clear".into(),
                on_confirm,
            },
            tasks,
            window,
            cx,
        );
    }

    fn clear_session(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self
            .agents
            .read(cx)
            .session(id)
            .map(|s| s.info.agent_name.clone())
        else {
            return;
        };
        let composer = self.new_composer(&agent, window, cx);
        self.agents
            .update(cx, |agents, cx| agents.clear(id, composer, cx));
    }
}
