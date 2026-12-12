//! The New session dialog (`006-new-session`, `027` contracts/ui.md): the
//! agent, the folder, how it runs, where it works, and the task.
//!
//! The dialog only gathers choices. The shell starts the session; a
//! worktree is created first, on the background executor, after the trust
//! check of `004` FR-019.

use std::path::PathBuf;

use coris_agent::{Installed, RunMode, Via, expand_home, suggest_branch, worktree_dir};
use coris_git::{GitRepository, Repository as _, is_valid_branch_name};
use coris_settings::{RunIn, SessionSettings};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, ClickEvent, Context, ElementId, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, WeakEntity,
    Window, div,
};

use crate::Shell;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, heading};

/// One agent card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCard {
    pub id: String,
    pub name: String,
    /// "Found on this computer", "Will be fetched on first start" or "Not
    /// installed: `<program>` not found".
    pub status: String,
    pub found: bool,
    pub chat: bool,
    pub terminal: bool,
    pub installable: bool,
}

/// One folder chip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderChoice {
    pub name: String,
    pub root: PathBuf,
    pub git: bool,
    /// Local branches, for the base chip and to keep names unique.
    pub branches: Vec<String>,
    pub default_branch: Option<String>,
    /// Another session already works in this folder's working copy.
    pub shared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    Worktree,
    Folder,
}

/// What Start session asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub agent_id: String,
    pub folder: PathBuf,
    pub run_mode: RunMode,
    /// `(branch, base, worktree directory)` for a new worktree.
    pub worktree: Option<(String, String, PathBuf)>,
    pub task: String,
}

pub struct NewSession {
    shell: WeakEntity<Shell>,
    pub cards: Vec<AgentCard>,
    pub agent: Option<String>,
    pub folders: Vec<FolderChoice>,
    pub folder: usize,
    pub run_as: RunMode,
    pub place: Where,
    pub branch: Entity<InputState>,
    /// The user typed in the branch field: the suggestion stops following
    /// the task.
    branch_edited: bool,
    pub base: Option<String>,
    pub task: Entity<TextareaState>,
    pub error: Option<String>,
    /// An install running, and the last lines of a failed one.
    pub installing: Option<String>,
    pub install_error: Option<(String, String)>,
    pub busy: bool,
    settings: SessionSettings,
    home: PathBuf,
    _subscriptions: Vec<Subscription>,
}

impl NewSession {
    pub fn new(
        shell: WeakEntity<Shell>,
        cards: Vec<AgentCard>,
        folders: Vec<FolderChoice>,
        folder: usize,
        settings: SessionSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let branch = cx.new(|cx| InputState::new(window, cx).placeholder("Branch name"));
        let task = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Describe the task (optional)")
                .rows(4)
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &task,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.suggest(window, cx),
                    InputEvent::PressEnter {
                        secondary: true, ..
                    } => this.start(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &branch,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.branch_edited = true;
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.start(window, cx),
                    _ => {}
                },
            ),
        ];
        let default = settings.default_agent.clone();
        let agent = cards
            .iter()
            .find(|c| c.id == default && c.found)
            .or_else(|| cards.iter().find(|c| c.found))
            .map(|c| c.id.clone());
        let mut this = Self {
            shell,
            cards,
            agent,
            folders,
            folder,
            run_as: RunMode::Chat,
            place: match settings.run_in {
                RunIn::Worktree => Where::Worktree,
                RunIn::Folder => Where::Folder,
            },
            branch,
            branch_edited: false,
            base: None,
            task,
            error: None,
            installing: None,
            install_error: None,
            busy: false,
            settings,
            home: std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from),
            _subscriptions: subscriptions,
        };
        this.fit_run_as();
        this.pick_folder(folder, window, cx);
        this
    }

    fn card(&self) -> Option<&AgentCard> {
        self.agent
            .as_ref()
            .and_then(|id| self.cards.iter().find(|c| c.id == *id))
    }

    fn current_folder(&self) -> Option<&FolderChoice> {
        self.folders.get(self.folder)
    }

    /// Chat needs an adapter and Terminal a CLI (US6.2).
    fn fit_run_as(&mut self) {
        if let Some(card) = self.card().cloned() {
            if self.run_as == RunMode::Chat && !card.chat && card.terminal {
                self.run_as = RunMode::Terminal;
            } else if self.run_as == RunMode::Terminal && !card.terminal && card.chat {
                self.run_as = RunMode::Chat;
            }
        }
    }

    pub fn pick_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.cards.iter().any(|c| c.id == id && c.found) {
            self.agent = Some(id.to_owned());
            self.fit_run_as();
            cx.notify();
        }
    }

    pub fn pick_folder(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.folders.len() {
            return;
        }
        self.folder = index;
        let folder = &self.folders[index];
        if !folder.git {
            self.place = Where::Folder;
        }
        self.base = folder
            .default_branch
            .clone()
            .or_else(|| folder.branches.first().cloned());
        self.branch_edited = false;
        self.suggest(window, cx);
    }

    /// The branch name from the task, unless the user typed one (R11).
    fn suggest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.branch_edited {
            cx.notify();
            return;
        }
        let task = self.task.read(cx).value().to_string();
        let taken: Vec<String> = self
            .current_folder()
            .map(|f| f.branches.clone())
            .unwrap_or_default();
        let name = suggest_branch(&self.settings.branch_prefix, &task, &|b| {
            taken.iter().any(|t| t == b)
        });
        self.branch
            .update(cx, |b, cx| b.set_value(name, window, cx));
        // set_value reports a change like typing would.
        self.branch_edited = false;
        cx.notify();
    }

    /// The next local branch as the base.
    fn cycle_base(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder() else {
            return;
        };
        if folder.branches.is_empty() {
            return;
        }
        let at = self
            .base
            .as_ref()
            .and_then(|b| folder.branches.iter().position(|x| x == b))
            .map_or(0, |i| (i + 1) % folder.branches.len());
        self.base = Some(folder.branches[at].clone());
        cx.notify();
    }

    fn worktree_path(&self, branch: &str) -> Option<PathBuf> {
        let folder = self.current_folder()?;
        let location = expand_home(&self.settings.worktree_location, &self.home);
        Some(worktree_dir(&location, &folder.name, branch))
    }

    /// The line above the buttons: what Start will do.
    pub fn summary(&self, cx: &App) -> String {
        let Some(card) = self.card() else {
            return "No agent is installed".into();
        };
        let Some(folder) = self.current_folder() else {
            return "Open a folder first".into();
        };
        let how = match self.run_as {
            RunMode::Chat => "chat",
            RunMode::Terminal => "terminal",
        };
        match self.place {
            Where::Worktree => format!(
                "{} in {} on a new branch {} ({how})",
                card.name,
                folder.name,
                self.branch.read(cx).value()
            ),
            Where::Folder => format!("{} in {} itself ({how})", card.name, folder.name),
        }
    }

    /// Checks the choices and asks the shell to start the session.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(card) = self.card().cloned() else {
            self.error = Some("No agent is installed".into());
            cx.notify();
            return;
        };
        let Some(folder) = self.current_folder().cloned() else {
            self.error = Some("Open a folder first".into());
            cx.notify();
            return;
        };
        let worktree = match self.place {
            Where::Folder => None,
            Where::Worktree => {
                let branch = self.branch.read(cx).value().trim().to_owned();
                if let Err(e) = is_valid_branch_name(&branch) {
                    self.error = Some(e.to_string());
                    cx.notify();
                    return;
                }
                if folder.branches.contains(&branch) {
                    self.error = Some(format!(
                        "A branch named \u{201c}{branch}\u{201d} already exists"
                    ));
                    cx.notify();
                    return;
                }
                let Some(base) = self.base.clone() else {
                    self.error = Some("The folder has no branch to start from".into());
                    cx.notify();
                    return;
                };
                let path = self.worktree_path(&branch).expect("a folder is chosen");
                Some((branch, base, path))
            }
        };
        let request = Request {
            agent_id: card.id,
            folder: folder.root,
            run_mode: self.run_as,
            worktree,
            task: self.task.read(cx).value().to_string(),
        };
        self.busy = true;
        self.error = None;
        let dialog = cx.entity().downgrade();
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| {
                shell.start_session_request(request, dialog, window, cx)
            });
        }
        cx.notify();
    }

    /// The shell could not start the session: the dialog stays open and
    /// nothing was created (US4.7).
    pub fn failed(&mut self, message: String, cx: &mut Context<Self>) {
        self.busy = false;
        self.error = Some(message);
        cx.notify();
    }

    /// Install on a missing built-in: the pinned `npm install`, on the
    /// user's click only (FR-002).
    fn install(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.installing.is_some() {
            return;
        }
        self.installing = Some(id.clone());
        self.install_error = None;
        cx.notify();
        let Some(shell) = self.shell.upgrade() else {
            return;
        };
        let job = shell.read(cx).agents.read(cx).install_job(&id);
        let Some(job) = job else {
            self.installing = None;
            return;
        };
        let task = cx.background_executor().spawn(job);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, _, cx| {
                this.installing = None;
                match result {
                    Ok(()) => {
                        if let Some(shell) = this.shell.upgrade() {
                            let cards = shell.update(cx, |shell, cx| {
                                shell
                                    .agents
                                    .update(cx, |agents, _| agents.rebuild_registry());
                                agent_cards(shell, cx)
                            });
                            this.cards = cards;
                            if this.agent.is_none() {
                                this.pick_agent(&id, cx);
                            }
                        }
                    }
                    Err(output) => this.install_error = Some((id.clone(), output)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The agent cards, from the registry.
pub fn agent_cards(shell: &Shell, cx: &App) -> Vec<AgentCard> {
    shell
        .agents
        .read(cx)
        .registry()
        .entries()
        .iter()
        .map(|entry| {
            let (status, installable) = match &entry.installed {
                Installed::Found { acp, .. } => (
                    match acp.as_ref().map(|a| a.via) {
                        Some(Via::Npx) => "Will be fetched on first start".to_owned(),
                        _ => "Found on this computer".to_owned(),
                    },
                    false,
                ),
                Installed::Missing {
                    program,
                    installable,
                } => (format!("Not installed: {program} not found"), *installable),
            };
            AgentCard {
                id: entry.definition.id.clone(),
                name: entry.definition.name.clone(),
                status,
                found: entry.is_found(),
                chat: entry.acp().is_some(),
                terminal: entry.cli().is_some(),
                installable,
            }
        })
        .collect()
}

/// The folder chips: whether each is a git repository, its branches, and
/// whether a session already works in its working copy. Reads only.
pub fn folder_choices(shell: &Shell, cx: &App) -> Vec<FolderChoice> {
    let agents = shell.agents.read(cx);
    shell
        .workspace
        .projects
        .iter()
        .filter(|p| p.available)
        .map(|p| {
            let repo = GitRepository::open(&p.root).ok();
            let branches = repo
                .as_ref()
                .and_then(|r| r.branch_choices().ok())
                .map(|choices| {
                    choices
                        .into_iter()
                        .filter(|c| !c.remote)
                        .map(|c| c.name)
                        .collect()
                })
                .unwrap_or_default();
            let default_branch = repo
                .as_ref()
                .and_then(|r| r.default_branch().ok().flatten());
            let shared = agents.sessions().iter().any(|s| {
                !s.info.state.is_ended()
                    && s.info.workdir == coris_agent::SessionWorkdir::Project(p.root.clone())
            });
            FolderChoice {
                name: p.name.clone(),
                root: p.root.clone(),
                git: repo.is_some(),
                branches,
                default_branch,
                shared,
            }
        })
        .collect()
}

fn section(label: &'static str) -> impl IntoElement {
    div().pt(size(theme::SPACE_12)).child(heading(label))
}

/// A two-line choice card: the label and what it means (`006` US2.1–2).
fn choice(
    id: impl Into<ElementId>,
    label: SharedString,
    hint: &'static str,
    active: bool,
    enabled: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id.into())
        .flex_1()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_2))
        .px(size(theme::SPACE_12))
        .py(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .when(enabled, |c| c.cursor_pointer())
        .when(!enabled, |c| c.opacity(theme::DISABLED_OPACITY))
        .when(active, |c| {
            c.bg(color(theme::SELECTED))
                .border_color(color(theme::PRIMARY))
                .text_color(color(theme::FOREGROUND_BRIGHT))
        })
        .child(label)
        .child(
            div()
                .text_size(size(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(hint),
        )
}

impl Render for NewSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = Fonts::mono(cx);
        let mut agents = div().flex().flex_col().gap(size(theme::SPACE_6));
        for card in &self.cards {
            let id = card.id.clone();
            let active = self.agent.as_ref() == Some(&card.id);
            let installing = self.installing.as_ref() == Some(&card.id);
            let mut row = div()
                .id(ElementId::Name(format!("agent-card-{}", card.id).into()))
                .h(size(theme::AGENT_CARD_HEIGHT))
                .px(size(theme::SPACE_12))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_10))
                .rounded(size(theme::RADIUS_CARD))
                .border_1()
                .border_color(color(if active {
                    theme::PRIMARY
                } else {
                    theme::BORDER_STRONG
                }))
                .when(active, |r| r.bg(color(theme::SELECTED)))
                .when(!card.found, |r| r.opacity(theme::DISABLED_OPACITY))
                .when(card.found, |r| {
                    r.cursor_pointer().on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_agent(&id, cx)),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color(theme::FOREGROUND_BRIGHT))
                                .child(card.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(size(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(if installing {
                                    "Installing\u{2026}".to_owned()
                                } else {
                                    card.status.clone()
                                }),
                        ),
                );
            if card.installable && !card.found && !installing {
                let id = card.id.clone();
                row = row.child(
                    chip()
                        .id(ElementId::Name(format!("agent-install-{}", card.id).into()))
                        .cursor_pointer()
                        .opacity(1.)
                        .child("Install")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.install(id.clone(), window, cx)
                        }))
                        .test_support(),
                );
            }
            agents = agents.child(row.test_support());
            if let Some((failed, output)) = &self.install_error
                && *failed == card.id
            {
                agents = agents.child(
                    div()
                        .id("agent-install-error")
                        .px(size(theme::SPACE_12))
                        .font_family(mono.clone())
                        .text_size(size(theme::TEXT_SM))
                        .text_color(color(theme::DANGER))
                        .child(output.clone())
                        .test_support(),
                );
            }
        }

        let mut folders = div().flex().flex_wrap().gap(size(theme::SPACE_6));
        for (index, folder) in self.folders.iter().enumerate() {
            folders = folders.child(
                chip()
                    .id(ElementId::Name(format!("folder-chip-{index}").into()))
                    .h(size(theme::CONTROL_HEIGHT))
                    .px(size(theme::SPACE_12))
                    .cursor_pointer()
                    .when(index == self.folder, |c| {
                        c.bg(color(theme::SELECTED))
                            .border_color(color(theme::PRIMARY))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                    })
                    .child(folder.name.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.pick_folder(index, window, cx)
                    }))
                    .test_support(),
            );
        }

        let card = self.card().cloned();
        let chat_ok = card.as_ref().is_some_and(|c| c.chat);
        let term_ok = card.as_ref().is_some_and(|c| c.terminal);
        let run_as = div()
            .flex()
            .gap(size(theme::SPACE_6))
            .child(
                choice(
                    "run-chat",
                    "Chat".into(),
                    "Native chat over ACP, with approvals and diff review",
                    self.run_as == RunMode::Chat,
                    chat_ok,
                )
                .when(chat_ok, |c| {
                    c.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.run_as = RunMode::Chat;
                        cx.notify();
                    }))
                })
                .test_support(),
            )
            .child(
                choice(
                    "run-terminal",
                    "Terminal".into(),
                    "Its own CLI, in a terminal tab",
                    self.run_as == RunMode::Terminal,
                    term_ok,
                )
                .when(term_ok, |c| {
                    c.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.run_as = RunMode::Terminal;
                        cx.notify();
                    }))
                })
                .test_support(),
            );

        let folder = self.current_folder().cloned();
        let git = folder.as_ref().is_some_and(|f| f.git);
        let mut place = div().flex().flex_col().gap(size(theme::SPACE_6)).child(
            div()
                .flex()
                .gap(size(theme::SPACE_6))
                .child(
                    choice(
                        "where-worktree",
                        "New git worktree".into(),
                        "Its own branch and folder, so agents do not collide",
                        self.place == Where::Worktree,
                        git,
                    )
                    .when(git, |c| {
                        c.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.place = Where::Worktree;
                            cx.notify();
                        }))
                    })
                    .test_support(),
                )
                .child(
                    choice(
                        "where-folder",
                        "In the folder itself".into(),
                        "Edits your working copy directly",
                        self.place == Where::Folder,
                        true,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.place = Where::Folder;
                        cx.notify();
                    }))
                    .test_support(),
                ),
        );
        if self.place == Where::Worktree {
            place = place.child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .child(div().text_color(color(theme::MUTED)).child("Branch"))
                    .child(
                        div()
                            .id("branch-field")
                            .flex_1()
                            .font_family(mono.clone())
                            .child(Input::new(&self.branch).h(size(theme::FIELD_HEIGHT)))
                            .test_support(),
                    )
                    .child(div().text_color(color(theme::MUTED)).child("from"))
                    .child(
                        chip()
                            .id("base-chip")
                            .h(size(theme::FIELD_HEIGHT))
                            .cursor_pointer()
                            .font_family(mono.clone())
                            .child(format!(
                                "{} \u{25be}",
                                self.base.as_deref().unwrap_or("\u{2014}")
                            ))
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.cycle_base(cx)),
                            )
                            .test_support(),
                    ),
            );
        } else if folder.as_ref().is_some_and(|f| f.shared) {
            place = place.child(
                div()
                    .id("shared-warning")
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::WARNING))
                    .child("Another session already works in this folder\u{2019}s working copy.")
                    .test_support(),
            );
        }
        if let Some(error) = &self.error {
            place = place.child(
                div()
                    .id("new-session-error")
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::DANGER))
                    .child(error.clone())
                    .test_support(),
            );
        }

        let can_start = card.as_ref().is_some_and(|c| c.found) && folder.is_some() && !self.busy;
        let summary = self.summary(cx);
        div()
            .id("new-session-dialog")
            .w(size(theme::NEW_SESSION_WIDTH))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .p(size(theme::SPACE_18))
            .text_size(size(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(size(theme::TEXT_DIALOG_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child("New session"),
                    )
                    .child(
                        div()
                            .id("new-session-close")
                            .cursor_pointer()
                            .text_color(color(theme::MUTED))
                            .child("\u{d7}")
                            .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
                            .test_support(),
                    ),
            )
            .child(section("AGENT"))
            .child(agents)
            .child(section("FOLDER"))
            .child(folders)
            .child(section("RUN AS"))
            .child(run_as)
            .child(section("WHERE IT WORKS"))
            .child(place)
            .child(section("TASK"))
            .child(
                div()
                    .id("task-field")
                    .child(Textarea::new(&self.task))
                    .test_support(),
            )
            .child(
                div()
                    .id("new-session-summary")
                    .pt(size(theme::SPACE_8))
                    .text_size(size(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(summary)
                    .test_support(),
            )
            .child(
                div()
                    .pt(size(theme::SPACE_8))
                    .flex()
                    .justify_end()
                    .gap(size(theme::SPACE_10))
                    .child(
                        chip()
                            .id("new-session-cancel")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_12))
                            .cursor_pointer()
                            .child("Cancel")
                            .on_click(|_: &ClickEvent, window, cx| window.close_dialog(cx))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("start-session")
                            .h(size(theme::CONTROL_HEIGHT))
                            .px(size(theme::SPACE_12))
                            .flex()
                            .items_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::AGENT))
                            .text_color(color(theme::PANEL))
                            .font_weight(FontWeight::MEDIUM)
                            .when(!can_start, |b| b.opacity(theme::DISABLED_OPACITY))
                            .when(can_start, |b| {
                                b.cursor_pointer().on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| this.start(window, cx),
                                ))
                            })
                            .child("Start session")
                            .test_support(),
                    ),
            )
            .test_support()
    }
}
