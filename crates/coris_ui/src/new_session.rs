//! The new session draft (`027` User Story 1b): an empty chat with the
//! pickers Folder, Where, Branch, Agent and Run as on its composer. Nothing
//! exists on disk until the first message is sent (FR-025).
//!
//! The draft only gathers choices. The shell starts the session; a worktree
//! is created, or the folder's branch switched, first, on the background
//! executor, after the trust check of `004` FR-019.

use std::collections::BTreeMap;
use std::path::PathBuf;

use coris_agent::{
    Choice, Installed, OwnControl, RunMode, SlashCommand, TriggerKind, Via, expand_home,
    last_commands, matching_commands, offered_choices, suggest_branch, trigger_at, with_choices,
    without_accents, worktree_dir,
};
use coris_git::{GitRepository, Repository as _, is_valid_branch_name};
use coris_settings::{RunIn, SessionSettings};
use gpui_kit::component::input::{
    Input, InputContent, InputEvent, InputState, Textarea, TextareaState,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    Role, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription,
    TestSupportExt as _, Toggled, WeakEntity, Window, div,
};

use crate::adapter_updates::AdapterUpdates;
use crate::agent_sessions::{DraftOptions, Refused};
use crate::composer::{
    CloseCommands, CommandDown, CommandUp, CompleteCommand, ModelPick, OnModelPick, PickCommand,
    commands_menu, commands_popup, info_line, model_button, model_menu, own_line, popup,
    refused_line, skill_text, styled_input,
};
use crate::icons::{Codicon, codicon};

use crate::Shell;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};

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
    /// The branch the folder's working copy is on.
    pub current: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    Worktree,
    Folder,
}

/// The picker whose menu is open; one at a time (US1b.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picker {
    Folder,
    Where,
    Branch,
    Agent,
    RunAs,
    /// The agent of attempt B, C or D (`066`), by its place in `attempts`.
    Attempt(usize),
    /// The model menu (`085`), over the button.
    Model,
}

/// What Start session asks the shell to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub agent_id: String,
    pub folder: PathBuf,
    pub run_mode: RunMode,
    /// `(branch, base, worktree directory)` for a new worktree.
    pub worktree: Option<(String, String, PathBuf)>,
    /// In the folder itself: the branch to switch its working copy to first.
    pub switch_to: Option<String>,
    pub task: String,
    pub attachments: Vec<coris_agent::Attachment>,
    /// One attempt of several (`066`); its `base` is filled in once the
    /// worktree exists.
    pub attempt: Option<coris_agent::attempts::AttemptOf>,
    /// The options the session takes before its first message (`085`).
    pub choices: Vec<Choice>,
    /// The folders it works in beside `folder` (`085` US4).
    pub folders: Vec<PathBuf>,
}

/// Who suggested the task of a draft.
struct Suggested {
    agent: String,
    /// The session it was suggested in.
    session: String,
    /// Its folder is not in the workspace.
    elsewhere: bool,
    /// What the task field held before.
    before: String,
}

pub struct NewSession {
    shell: WeakEntity<Shell>,
    pub cards: Vec<AgentCard>,
    pub agent: Option<String>,
    /// The agents of attempts B to D, after the first (`066` US1).
    pub attempts: Vec<String>,
    pub folders: Vec<FolderChoice>,
    pub folder: usize,
    /// "Also work in": the real paths of more folders (`085` US4).
    pub also: Vec<PathBuf>,
    pub run_as: RunMode,
    pub place: Where,
    pub branch: Entity<InputState>,
    /// The user typed in the branch field: the suggestion stops following
    /// the task.
    branch_edited: bool,
    pub base: Option<String>,
    /// In the folder itself: the branch to work on.
    pub work_on: Option<String>,
    /// What the user chose of each agent's options (`085`).
    choices: BTreeMap<String, Vec<Choice>>,
    /// The option whose values the model menu lists.
    unfolded: Option<String>,
    model_focus: FocusHandle,
    /// The choice the shown agent did not take.
    refused: Option<Refused>,
    /// A command that was not sent, as Coris has its own control for it
    /// (`085` US5).
    own: Option<String>,
    pub open: Option<Picker>,
    /// The filter box of the Folder and Branch menus.
    filter: Entity<InputState>,
    pub task: Entity<TextareaState>,
    /// The commands menu, opened by a slash in the task: its highlighted
    /// row and its scroll.
    pub commands_open: bool,
    /// Images and files pasted into the task (`043`).
    pub attachments: Vec<coris_agent::Attachment>,
    next_attachment: u32,
    command_pick: usize,
    command_scroll: ScrollHandle,
    /// The task came from an agent's suggestion (`089` US7).
    suggested: Option<Suggested>,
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
                .placeholder("Describe the task. Type @ to mention a file, / for a skill.")
                .auto_grow(theme::COMPOSER_MIN_ROWS, theme::COMPOSER_MIN_ROWS * 4)
                .submit_on_enter(true)
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        let subscriptions = vec![
            cx.subscribe_in(
                &task,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        if this.task.read(cx).value().trim().is_empty() {
                            this.suggested = None;
                        }
                        this.follow_slash(cx);
                        this.suggest(window, cx)
                    }
                    // The first message creates the session (US1b.10).
                    InputEvent::PressEnter { shift: false, .. }
                        if !this.task.read(cx).value().trim().is_empty()
                            || !this.attachments.is_empty() =>
                    {
                        this.start(window, cx)
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &branch,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        this.branch_edited = true;
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        this.open = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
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
            attempts: Vec::new(),
            folders,
            folder,
            also: Vec::new(),
            run_as: RunMode::Chat,
            place: match settings.run_in {
                RunIn::Worktree => Where::Worktree,
                RunIn::Folder => Where::Folder,
            },
            branch,
            branch_edited: false,
            base: None,
            work_on: None,
            choices: BTreeMap::new(),
            unfolded: None,
            model_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            refused: None,
            own: None,
            open: None,
            filter,
            task,
            commands_open: false,
            attachments: Vec::new(),
            next_attachment: 0,
            command_pick: 0,
            command_scroll: ScrollHandle::new(),
            suggested: None,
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

    /// The commands and skills the chosen agent offers in the chosen
    /// folder: those of the agent started for the draft, else those it last
    /// offered there (`027` FR-024, `043`).
    fn commands(&self, cx: &App) -> Vec<SlashCommand> {
        let (Some(card), Some(folder), Some(shell)) =
            (self.card(), self.current_folder(), self.shell.upgrade())
        else {
            return Vec::new();
        };
        let agents = shell.read(cx).agents.read(cx);
        // The agent started for this draft lists them fresh (`043`).
        let warm = agents.warm_commands(&card.id, &folder.root);
        if !warm.is_empty() {
            return warm.to_vec();
        }
        last_commands(
            agents.sessions().iter().map(|s| &s.info),
            &card.id,
            &folder.root,
        )
        .to_vec()
    }

    /// Paste: images and copied files attach, as in a session's composer;
    /// anything else stays text (`043`).
    fn paste(&mut self, item: &gpui_kit::ClipboardItem, cx: &mut Context<Self>) -> bool {
        use gpui_kit::ClipboardEntry;
        let mut handled = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(image) => {
                    self.next_attachment += 1;
                    let mime = image.format.mime_type();
                    let ext = mime.rsplit('/').next().unwrap_or("png");
                    let name = format!("image-{}.{ext}", self.next_attachment);
                    self.attachments.push(coris_agent::check_image(
                        self.next_attachment,
                        &name,
                        mime,
                        image.bytes.clone().into(),
                    ));
                    handled = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.attach_paths(paths.paths());
                    handled = true;
                }
                _ => {}
            }
        }
        if handled {
            cx.notify();
        }
        handled
    }

    /// Attaches files: sized and sniffed now, read at Start.
    pub fn attach_paths(&mut self, paths: &[PathBuf]) {
        for path in paths.iter().filter(|p| p.is_file()) {
            self.next_attachment += 1;
            self.attachments
                .push(coris_agent::check_file(self.next_attachment, path));
        }
    }

    /// Takes a session composer's draft, moved here by picking another
    /// agent (`012` FR-011): its text after any already typed, its skills,
    /// its attachments. A mention becomes its "@label" text, as the draft
    /// has no mentions.
    pub fn take_draft(
        &mut self,
        moved: &InputContent,
        attachments: Vec<coris_agent::Attachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mine = self.task.read(cx).content();
        let gap = if mine.text().is_empty() || mine.text().ends_with(char::is_whitespace) {
            ""
        } else {
            " "
        };
        let offset = mine.text().len() + gap.len();
        let mut content = InputContent::new(format!("{}{gap}{}", mine.text(), moved.text()));
        let skills = moved
            .tokens()
            .iter()
            .filter(|s| s.token().id().starts_with("skill:"));
        let spans =
            mine.tokens().iter().map(|s| (s.range(), s.token())).chain(
                skills.map(|s| (s.range().start + offset..s.range().end + offset, s.token())),
            );
        for (range, token) in spans {
            if let Ok(next) = content.clone().with_token(range, token.clone()) {
                content = next;
            }
        }
        let end = content.text().len();
        self.task.update(cx, |t, cx| {
            t.set_value(content, window, cx);
            t.set_selected_range(end..end, cx);
        });
        for mut attachment in attachments {
            self.next_attachment += 1;
            attachment.id = self.next_attachment;
            self.attachments.push(attachment);
        }
        cx.notify();
    }

    /// Attach: pick files, as the session composer's "+" does (`048` US4).
    fn pick_attachments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                this.update(cx, |this, cx| {
                    this.attach_paths(&paths);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// The pasted attachments with a remove mark: images as thumbnails, files
    /// as chips with their size.
    fn attachment_chips(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.attachments.is_empty() {
            return None;
        }
        let chips = self.attachments.iter().enumerate().map(|(ix, a)| {
            let id = a.id;
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.attachments.retain(|a| a.id != id);
                cx.notify();
            });
            if let Some(thumb) = crate::widgets::thumbnail(
                ElementId::Name(format!("draft-attachment-thumb-{ix}").into()),
                a,
            ) {
                return thumb
                    .child(
                        crate::widgets::thumbnail_remove(ElementId::Name(
                            format!("draft-attachment-remove-{ix}").into(),
                        ))
                        .on_click(remove)
                        .test_support(),
                    )
                    .test_support()
                    .into_any_element();
            }
            crate::widgets::chip()
                .id(ElementId::Name(format!("draft-attachment-{ix}").into()))
                .aria_label(format!("{} {}", a.name, crate::composer::size_text(a.size)))
                .border_color(color(theme::BORDER_STRONG))
                .child(a.name.clone())
                .child(
                    div()
                        .text_color(color(theme::SUBTLE))
                        .child(crate::composer::size_text(a.size)),
                )
                .child(
                    div()
                        .id(ElementId::Name(
                            format!("draft-attachment-remove-{ix}").into(),
                        ))
                        .aria_label("Remove attachment")
                        .cursor_pointer()
                        .child(crate::icons::codicon(
                            Codicon::Close,
                            theme::ICON_SIZE_SMALL,
                            theme::MUTED,
                        ))
                        .on_click(remove)
                        .test_support(),
                )
                .test_support()
                .into_any_element()
        });
        Some(
            div()
                .id("draft-attachments")
                .flex()
                .flex_wrap()
                .gap(size(theme::SPACE_6))
                .children(chips)
                .test_support()
                .into_any_element(),
        )
    }

    /// The agent and folder to start early, for a chat (`043`), and what was
    /// chosen for the agent before.
    pub fn warm_target(&self) -> Option<(String, PathBuf, Vec<Choice>)> {
        let card = self
            .card()
            .filter(|c| c.chat && self.run_as == RunMode::Chat)?;
        let mut choices = self.choices.get(&card.id).cloned().unwrap_or_default();
        for choice in &mut choices {
            // Another model may not have it: that stops nothing here.
            choice.kept = true;
        }
        let folder = self.current_folder()?.root.clone();
        Some((card.id.clone(), folder, choices))
    }

    /// What the agent offers, with the user's choices in it (`085` US1).
    pub fn options(&self, cx: &App) -> DraftOptions {
        let (Some((agent, folder, choices)), Some(shell)) =
            (self.warm_target(), self.shell.upgrade())
        else {
            return DraftOptions::None;
        };
        match shell
            .read(cx)
            .agents
            .read(cx)
            .draft_options(&agent, &folder)
        {
            DraftOptions::Known(config) => DraftOptions::Known(with_choices(config, &choices)),
            other => other,
        }
    }

    /// The choices the session gets: those the button shows.
    fn chosen(&self, cx: &App) -> Vec<Choice> {
        let (DraftOptions::Known(config), Some(card)) = (self.options(cx), self.card()) else {
            return Vec::new();
        };
        let choices = self.choices.get(&card.id);
        offered_choices(&config, choices.map_or(&[], Vec::as_slice))
    }

    fn pick_option(&mut self, pick: ModelPick, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let (option, value, model) = match pick {
            ModelPick::Set {
                option,
                value,
                model,
            } => (option, value, model),
            ModelPick::Unfold(option) => {
                self.unfolded = (self.unfolded.as_ref() != Some(&option)).then_some(option);
                return;
            }
        };
        let (DraftOptions::Known(config), Some((agent, folder, _))) =
            (self.options(cx), self.warm_target())
        else {
            return;
        };
        let Some(choice) = config
            .iter()
            .find(|c| c.id == option)
            .map(|c| c.choice(&value))
        else {
            return;
        };
        self.refused = None;
        if let Some(shell) = self.shell.upgrade() {
            let agents = shell.read(cx).agents.read(cx);
            agents.choose_in_draft(&agent, &folder, &choice);
        }
        let choices = self.choices.entry(agent).or_default();
        choices.retain(|c| c.option != option);
        choices.push(choice);
        if model {
            self.open = None;
            self.task.update(cx, |t, cx| t.focus(window, cx));
        }
    }

    /// Opens the model menu, the focus on its button: Tab goes on into it.
    pub(crate) fn open_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(Picker::Model);
        self.model_focus.focus(window, cx);
        cx.notify();
    }

    /// The control of Coris that the message is a command for. The CLI in a
    /// terminal has its own.
    fn own_control(&self, text: &str, cx: &App) -> Option<OwnControl> {
        if self.run_as == RunMode::Terminal || !self.attachments.is_empty() {
            return None;
        }
        let models = matches!(self.options(cx), DraftOptions::Known(_));
        let agent = &self.card()?.id;
        crate::agent_sessions::own_control(agent, text, &self.commands(cx), models, cx)
    }

    /// "Claude Code has no /logout here. Coris has its own."
    fn own_line(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let typed = self.own.as_ref()?;
        if self.task.read(cx).value().trim() != typed {
            return None;
        }
        let control = self.own_control(typed, cx)?;
        let agent = self.card()?.id.clone();
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.task.update(cx, |t, cx| t.set_value("", window, cx));
            let (shell, agent) = (this.shell.clone(), agent.clone());
            // The window reads this draft: not while it is being changed.
            window.defer(cx, move |window, cx| {
                shell
                    .update(cx, |s, cx| s.open_own_control(control, &agent, window, cx))
                    .ok();
            });
        });
        Some(own_line(&self.agent_name(), typed, control, open))
    }

    /// "Start Session" of a suggested task: its prompt after what the task
    /// field holds (`089` US7.2).
    pub(crate) fn suggest_task(
        &mut self,
        from: &coris_agent::SessionInfo,
        prompt: &str,
        elsewhere: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.task.read(cx).value().to_string();
        self.task.update(cx, |t, cx| {
            crate::session_messages::append(t, prompt, window, cx)
        });
        self.suggested = Some(Suggested {
            agent: from.agent_name.clone(),
            session: from.title.clone(),
            elsewhere,
            before,
        });
        cx.notify();
    }

    /// "Suggested by Claude Code in “X” · not sent", with Clear.
    fn suggested_line(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let s = self.suggested.as_ref()?;
        let mut text = format!(
            "Suggested by {} in \u{201c}{}\u{201d} \u{b7} not sent",
            s.agent, s.session
        );
        if s.elsewhere {
            text.push_str(
                ". Its folder is not in this workspace, so this is the folder of that session.",
            );
        }
        Some(
            div()
                .id("draft-suggested")
                .aria_label(text.clone())
                .flex()
                .items_center()
                .gap(size(theme::SPACE_7))
                .px(size(theme::SPACE_2))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(codicon(
                    Codicon::Lightbulb,
                    theme::ICON_SIZE_SMALL,
                    theme::WARNING,
                ))
                .child(div().flex_1().min_w_0().child(text))
                .child(
                    crate::chat::link("draft-suggested-clear".into(), "Clear")
                        .role(gpui_kit::Role::Button)
                        .tab_index(0)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if let Some(s) = this.suggested.take() {
                                this.task
                                    .update(cx, |t, cx| t.set_value(s.before, window, cx));
                            }
                            cx.notify();
                        }))
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        )
    }

    /// Why the draft has no models and skills: its agent does not start in a
    /// folder that is not trusted (`085` US1.2).
    fn untrusted_line(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (_, folder, _) = self.warm_target()?;
        if self.shell.upgrade()?.read(cx).is_trusted_folder(&folder) {
            return None;
        }
        let text = format!(
            "{} is not trusted yet. Trust it to see {}\u{2019}s models and skills.",
            coris_agent::folders::name(&folder),
            self.agent_name(),
        );
        let trust = cx.listener(|this, _: &ClickEvent, window, cx| {
            let shell = this.shell.clone();
            window.defer(cx, move |window, cx| {
                shell
                    .update(cx, |s, cx| s.trust_draft_folder(window, cx))
                    .ok();
            });
        });
        let (id, button) = ("draft-untrusted", "draft-trust");
        Some(info_line(id, button, text, "Trust Folder\u{2026}", trust))
    }

    /// The agent did not take a choice: the button is back at what holds.
    pub fn choice_refused(
        &mut self,
        agent: &str,
        refused: &Choice,
        reason: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(choices) = self.choices.get_mut(agent) {
            choices.retain(|c| c.option != refused.option || c.value != refused.value);
        }
        if self.agent.as_deref() == Some(agent) {
            self.refused = Some(Refused {
                name: refused.name.clone(),
                reason: reason.to_owned(),
                unsent: false,
            });
        }
        cx.notify();
    }

    /// The commands the slash being typed matches, else all of them.
    fn listed(&self, cx: &App) -> Vec<SlashCommand> {
        let commands = self.commands(cx);
        let text = skill_text(&self.task, cx);
        match matching_commands(&commands, &text) {
            Some(listed) => listed.into_iter().cloned().collect(),
            None => commands,
        }
    }

    /// A slash being typed opens the commands menu at its first row; other
    /// text closes it.
    fn follow_slash(&mut self, cx: &mut Context<Self>) {
        let (text, caret) = {
            let t = self.task.read(cx);
            (t.value().to_string(), t.cursor())
        };
        let typing = trigger_at(&text, caret).is_some_and(|t| t.kind == TriggerKind::Skill)
            && !self.commands(cx).is_empty();
        if typing || self.commands_open {
            self.commands_open = typing;
            self.command_pick = 0;
            self.command_scroll.scroll_to_item(0);
            cx.notify();
        }
    }

    fn move_command_pick(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.listed(cx).len();
        if count == 0 {
            return;
        }
        self.command_pick =
            (self.command_pick as isize + delta).rem_euclid(count as isize) as usize;
        self.command_scroll.scroll_to_item(self.command_pick);
        cx.notify();
    }

    /// Puts the listed command at `ix` (the highlighted one when `None`) in
    /// place of the slash word being typed, as the session composer does.
    fn pick_command(&mut self, ix: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.commands_open = false;
        cx.notify();
        let Some(name) = self
            .listed(cx)
            .get(ix.unwrap_or(self.command_pick))
            .map(|c| c.name.clone())
        else {
            return;
        };
        let (value, caret) = {
            let t = self.task.read(cx);
            (t.value().to_string(), t.cursor())
        };
        let range = trigger_at(&value, caret)
            .filter(|t| t.kind == TriggerKind::Skill)
            .map_or(0..0, |t| t.start..caret);
        let token = gpui_kit::component::input::InlineToken::new(
            format!("skill:{name}"),
            format!("/{name}"),
        );
        self.task.update(cx, |t, cx| {
            if t.replace_range_with_token(range, token, window, cx).is_ok() {
                t.insert(" ", window, cx);
            }
            t.focus(window, cx);
        });
        // The insert reopens the menu on the slash; the pick closes it.
        self.commands_open = false;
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
            self.refused = None;
            self.unfolded = None;
            self.fit_run_as();
            cx.notify();
        }
    }

    /// "+ agent": another attempt, with an installed agent not yet picked
    /// when there is one (`066` US1.1).
    pub fn add_attempt(&mut self, cx: &mut Context<Self>) {
        if self.place != Where::Worktree
            || self.attempts.len() + 1 >= coris_agent::attempts::MAX_ATTEMPTS
        {
            return;
        }
        let picked: Vec<&String> = self.agent.iter().chain(&self.attempts).collect();
        let found = self.cards.iter().filter(|c| c.found);
        let Some(id) = found
            .clone()
            .find(|c| !picked.contains(&&c.id))
            .or_else(|| found.clone().next())
            .map(|c| c.id.clone())
        else {
            return;
        };
        self.attempts.push(id);
        cx.notify();
    }

    pub fn remove_attempt(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.attempts.len() {
            self.attempts.remove(index);
            self.open = None;
            cx.notify();
        }
    }

    pub fn pick_attempt_agent(&mut self, index: usize, id: &str, cx: &mut Context<Self>) {
        if index < self.attempts.len() && self.cards.iter().any(|c| c.id == id && c.found) {
            self.attempts[index] = id.to_owned();
        }
        self.open = None;
        cx.notify();
    }

    pub fn pick_folder(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.folders.len() {
            return;
        }
        self.folder = index;
        let folder = &self.folders[index];
        if let Ok(own) = folder.root.canonicalize() {
            self.also.retain(|f| !f.starts_with(&own));
        }
        if !folder.git {
            self.place = Where::Folder;
            self.attempts.clear();
        }
        self.base = folder
            .default_branch
            .clone()
            .or_else(|| folder.branches.first().cloned());
        self.work_on = folder.current.clone().or_else(|| self.base.clone());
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

    /// The name of the draft's agent.
    pub fn agent_name(&self) -> String {
        self.card().map(|c| c.name.clone()).unwrap_or_default()
    }

    /// Why the draft's session can have one folder only, when it can.
    fn also_refused(&self, cx: &App) -> Option<String> {
        if !self.attempts.is_empty() {
            return Some("Attempts work in their own worktrees only".into());
        }
        if self.run_as == RunMode::Terminal {
            return Some("A session in a terminal works in one folder only".into());
        }
        let shell = self.shell.upgrade()?;
        let card = self.card()?;
        let agents = shell.read(cx).agents.read(cx);
        agents
            .works_in_one_folder(&card.id)
            .then(|| crate::agent_sessions::one_folder_only(&card.name))
    }

    /// The added folders the session gets.
    fn also_in_use(&self, cx: &App) -> &[PathBuf] {
        match self.also_refused(cx) {
            Some(_) => &[],
            None => &self.also,
        }
    }

    /// The folders "Also work in" lists: those of the workspace but the
    /// chosen one, and the others that were added.
    fn also_rows(&self) -> Vec<PathBuf> {
        let real = |f: &FolderChoice| f.root.canonicalize().unwrap_or_else(|_| f.root.clone());
        let own = self.current_folder().map(real);
        let mut rows: Vec<PathBuf> = self
            .folders
            .iter()
            .map(real)
            .filter(|f| own.as_ref().is_none_or(|own| !f.starts_with(own)))
            .collect();
        for folder in &self.also {
            if !rows.contains(folder) {
                rows.push(folder.clone());
            }
        }
        rows
    }

    /// The checked folder `real` joins the session to be.
    pub fn also_work_in(&mut self, real: PathBuf, cx: &mut Context<Self>) {
        self.also = coris_agent::folders::with(&self.also, real);
        cx.notify();
    }

    /// A row of "Also work in": off again, or on once it is trusted.
    fn toggle_also(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.also_refused(cx).is_some() {
            return;
        }
        if self.also.contains(&folder) {
            self.also.retain(|f| *f != folder);
            return cx.notify();
        }
        let shell = self.shell.clone();
        // The window reads this draft: not while it is being changed.
        window.defer(cx, move |window, cx| {
            shell
                .update(cx, |s, cx| s.add_draft_folder(&folder, window, cx))
                .ok();
        });
    }

    /// Opens or closes a picker's menu.
    pub fn toggle(&mut self, picker: Picker, window: &mut Window, cx: &mut Context<Self>) {
        self.open = (self.open != Some(picker)).then_some(picker);
        self.filter.update(cx, |f, cx| f.set_value("", window, cx));
        cx.notify();
    }

    pub fn pick_where(&mut self, place: Where, cx: &mut Context<Self>) {
        if place == Where::Worktree && !self.current_folder().is_some_and(|f| f.git) {
            return;
        }
        self.place = place;
        if place == Where::Folder {
            // Several attempts need a worktree each (`066` US1.3).
            self.attempts.clear();
        }
        self.open = None;
        cx.notify();
    }

    pub fn pick_run_as(&mut self, run_as: RunMode, cx: &mut Context<Self>) {
        let ok = self.card().is_some_and(|c| match run_as {
            RunMode::Chat => c.chat,
            RunMode::Terminal => c.terminal,
        });
        if ok {
            self.run_as = run_as;
        }
        self.open = None;
        cx.notify();
    }

    /// A branch from the Branch menu: the worktree's base, or the branch the
    /// folder itself works on.
    pub fn pick_branch(&mut self, name: &str, cx: &mut Context<Self>) {
        match self.place {
            Where::Worktree => self.base = Some(name.to_owned()),
            Where::Folder => self.work_on = Some(name.to_owned()),
        }
        self.open = None;
        cx.notify();
    }

    /// The local branches the Branch menu lists, the default first, those
    /// the filter leaves.
    fn branch_rows(&self, cx: &App) -> Vec<String> {
        let Some(folder) = self.current_folder() else {
            return Vec::new();
        };
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let mut rows: Vec<String> = folder.default_branch.iter().cloned().collect();
        rows.extend(
            folder
                .branches
                .iter()
                .filter(|b| Some(*b) != folder.default_branch.as_ref())
                .cloned(),
        );
        rows.retain(|b| query.is_empty() || b.to_lowercase().contains(&query));
        rows
    }

    /// The folders the Folder menu lists, by index, those the filter leaves.
    fn folder_rows(&self, cx: &App) -> Vec<usize> {
        let query = self.filter.read(cx).value().trim().to_lowercase();
        (0..self.folders.len())
            .filter(|i| query.is_empty() || self.folders[*i].name.to_lowercase().contains(&query))
            .collect()
    }

    /// "What should <agent> do in <folder>?"
    pub fn heading(&self) -> String {
        match (self.card(), self.current_folder()) {
            (Some(card), Some(folder)) => {
                format!("What should {} do in {}?", card.name, folder.name)
            }
            (None, _) => "No agent is installed".into(),
            (_, None) => "Open a folder first".into(),
        }
    }

    /// The sidebar row's second line: "<agent> · new worktree" or
    /// "<agent> · <branch>" (US1b.3).
    pub fn row_detail(&self) -> String {
        let agent = self.card().map(|c| c.name.clone()).unwrap_or_default();
        match self.place {
            Where::Worktree => format!("{agent} \u{b7} new worktree"),
            Where::Folder => format!(
                "{agent} \u{b7} {}",
                self.work_on.as_deref().unwrap_or("working copy")
            ),
        }
    }

    /// The folder the draft is under in the sidebar.
    pub fn folder_root(&self) -> Option<&PathBuf> {
        self.current_folder().map(|f| &f.root)
    }

    fn worktree_path(&self, branch: &str) -> Option<PathBuf> {
        let folder = self.current_folder()?;
        let location = expand_home(&self.settings.worktree_location, &self.home);
        Some(worktree_dir(&location, &folder.name, branch))
    }

    /// The line under the composer: the choice in words (US1b.9).
    pub fn summary(&self, cx: &App) -> String {
        let Some(card) = self.card() else {
            return "No agent is installed".into();
        };
        let Some(folder) = self.current_folder() else {
            return "Open a folder first".into();
        };
        let how = match self.run_as {
            RunMode::Chat => "as chat",
            RunMode::Terminal => "in a terminal",
        };
        let dash = "\u{2014}";
        if !self.attempts.is_empty() {
            let text = format!("{} attempts, one worktree each", self.attempts.len() + 1);
            // The choices are the first agent's (`085` FR-008).
            if self.attempts.iter().all(|a| *a == card.id) || self.chosen(cx).is_empty() {
                return text;
            }
            return format!(
                "{text}. The model and options are for {}; other agents use their default.",
                card.name
            );
        }
        let also = match self.also_in_use(cx) {
            [] => String::new(),
            also => format!(
                ". Also in {}, directly in {}",
                coris_agent::folders::names(also),
                if also.len() == 1 {
                    "that folder"
                } else {
                    "those folders"
                }
            ),
        };
        let place = match self.place {
            Where::Worktree => format!(
                "{} in {}, {how}, on a new worktree from {}",
                card.name,
                folder.name,
                self.base.as_deref().unwrap_or(dash)
            ),
            Where::Folder => match self.work_on.as_deref() {
                Some(branch) => format!(
                    "{} in {}, {how}, in your working copy on {branch}",
                    card.name, folder.name
                ),
                None => format!(
                    "{} in {}, {how}, in your working copy",
                    card.name, folder.name
                ),
            },
        };
        place + &also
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
        let typed = self.task.read(cx).value().trim().to_owned();
        if self.own_control(&typed, cx).is_some() {
            self.own = Some(typed);
            cx.notify();
            return;
        }
        let worktree = match self.place {
            Where::Folder => None,
            Where::Worktree => {
                let branch = without_accents(self.branch.read(cx).value().trim());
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
        let switch_to = match self.place {
            Where::Folder => self
                .work_on
                .clone()
                .filter(|b| Some(b) != folder.current.as_ref()),
            Where::Worktree => None,
        };
        let request = Request {
            agent_id: card.id,
            folder: folder.root,
            run_mode: self.run_as,
            worktree,
            switch_to,
            task: self.task.read(cx).value().to_string(),
            attachments: self.attachments.clone(),
            attempt: None,
            choices: self.chosen(cx),
            folders: self.also_in_use(cx).to_vec(),
        };
        self.open = None;
        self.busy = true;
        self.error = None;
        let dialog = cx.entity().downgrade();
        let requests = self.attempt_requests(request.clone(), &folder.branches);
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| match requests {
                Some(requests) => shell.start_attempts(requests, dialog, window, cx),
                None => shell.start_session_request(request, dialog, window, cx),
            });
        }
        cx.notify();
    }

    /// With several attempts, one request per attempt: its agent, a branch
    /// of its own (`-b`, `-c`, `-d` after the typed one) and its worktree,
    /// all from the same base (`066` US1.4).
    pub(crate) fn attempt_requests(
        &self,
        first: Request,
        taken: &[String],
    ) -> Option<Vec<Request>> {
        use coris_agent::attempts::{AttemptOf, attempt_branches, letter};
        if self.attempts.is_empty() {
            return None;
        }
        let (branch, base, _) = first.worktree.clone()?;
        let agents: Vec<String> = std::iter::once(first.agent_id.clone())
            .chain(self.attempts.iter().cloned())
            .collect();
        let branches = attempt_branches(&branch, agents.len(), &|b| taken.iter().any(|t| t == b));
        let requests = agents
            .into_iter()
            .zip(branches)
            .enumerate()
            .map(|(i, (agent_id, branch))| Request {
                // Another agent has other models (`085` FR-008).
                choices: if agent_id == first.agent_id {
                    first.choices.clone()
                } else {
                    Vec::new()
                },
                agent_id,
                worktree: self
                    .worktree_path(&branch)
                    .map(|path| (branch.clone(), base.clone(), path)),
                attempt: Some(AttemptOf {
                    group: first
                        .worktree
                        .as_ref()
                        .map(|w| w.0.clone())
                        .unwrap_or_default(),
                    letter: letter(i),
                    base: String::new(),
                }),
                ..first.clone()
            })
            .collect();
        Some(requests)
    }

    /// The shell could not start the session: the draft keeps the message
    /// and the choices for another try, and nothing was created (US1b.12).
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
        let agents = shell.read(cx).agents.clone();
        let pin = agents.read(cx).adapter(&id).map(|a| a.pin.clone());
        let task = AdapterUpdates::global(cx)
            .zip(pin)
            .and_then(|(model, pin)| {
                model.update(cx, |m, cx| m.install(&id, pin, None, &agents, cx))
            });
        let Some(task) = task else {
            self.installing = None;
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, _, cx| {
                this.installing = None;
                match result {
                    Ok(()) => {
                        if let Some(shell) = this.shell.upgrade() {
                            this.cards = agent_cards(shell.read(cx).agents.read(cx));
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
pub fn agent_cards(agents: &crate::agent_sessions::AgentSessions) -> Vec<AgentCard> {
    agents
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
            let local: Vec<_> = repo
                .as_ref()
                .and_then(|r| r.branch_choices().ok())
                .unwrap_or_default()
                .into_iter()
                .filter(|c| !c.remote)
                .collect();
            let current = local.iter().find(|c| c.current).map(|c| c.name.clone());
            let branches = local.into_iter().map(|c| c.name).collect();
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
                current,
            }
        })
        .collect()
}

/// A pill of the toolbar on the composer.
fn pill(id: impl Into<ElementId>, open: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id.into())
        .h(size(theme::DRAFT_PILL_HEIGHT))
        .px(size(theme::DRAFT_PILL_PADDING))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .whitespace_nowrap()
        .cursor_pointer()
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .when(open, |p| p.bg(color(theme::ELEVATED)))
        .hover(|p| p.bg(color(theme::ELEVATED)))
}

/// A menu row: a name, and what it means or a tag at the right.
fn row(id: impl Into<ElementId>, checked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id.into())
        .min_h(size(theme::MENU_ITEM_HEIGHT))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_ICON_BUTTON))
        .cursor_pointer()
        .text_color(color(theme::FOREGROUND_BRIGHT))
        .when(checked, |r| r.bg(color(theme::SELECTED)))
        .hover(|r| r.bg(color(theme::ELEVATED)))
}

/// A row with a second line, for Where and Run as.
fn two_line(
    id: &'static str,
    name: &'static str,
    sub: String,
    checked: bool,
    enabled: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    row(id, checked)
        .py(size(theme::SPACE_6))
        .when(!enabled, |r| {
            r.opacity(theme::DISABLED_OPACITY).cursor_default()
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(size(theme::SPACE_2))
                .child(name)
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(sub),
                ),
        )
}

fn caption(text: &'static str) -> impl IntoElement {
    div()
        .px(size(theme::SPACE_12))
        .pt(size(theme::SPACE_6))
        .pb(size(theme::SPACE_2))
        .text_size(theme::text(theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

impl NewSession {
    /// The model at the right of the composer: a button once there is
    /// something to choose (`085` US1).
    fn model_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = |text: String| div().text_color(color(theme::MUTED)).child(text);
        let name = self.card().map(|c| c.name.clone()).unwrap_or_default();
        if self.run_as == RunMode::Terminal {
            return text(format!("Opens {name} in a terminal")).into_any_element();
        }
        let config = match self.options(cx) {
            DraftOptions::Known(config) => config,
            DraftOptions::Reading => {
                return text("Reading models\u{2026}".into())
                    .id("draft-model-reading")
                    .aria_label("Reading models")
                    .test_support()
                    .into_any_element();
            }
            DraftOptions::None => return text("Default model".into()).into_any_element(),
        };
        let open = self.open == Some(Picker::Model);
        let focus = Some(&self.model_focus);
        let button = model_button("draft-model", &config, "Default model", open, focus)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.toggle(Picker::Model, window, cx)
            }))
            .test_support();
        let draft = cx.entity().downgrade();
        let pick: OnModelPick = std::rc::Rc::new(move |pick, window, cx| {
            draft
                .update(cx, |this, cx| this.pick_option(pick, window, cx))
                .ok();
        });
        div()
            .relative()
            .child(button)
            .when(open, |this| {
                this.on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        this.open = None;
                        this.task.update(cx, |t, cx| t.focus(window, cx));
                        cx.notify();
                    }
                }))
                .child(gpui_kit::deferred(
                    popup("draft-model-menu", theme::MODEL_MENU_WIDTH)
                        .right_0()
                        .max_h(size(theme::DRAFT_MENU_MAX_HEIGHT))
                        .overflow_y_scroll()
                        .whitespace_normal()
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.open = None;
                            cx.notify();
                        }))
                        .child(model_menu(&config, &name, self.unfolded.as_deref(), pick))
                        .test_support(),
                ))
            })
            .into_any_element()
    }

    /// The open picker's menu, under the toolbar.
    /// "Also work in" (`085` US4.1): a check for each folder, "Another
    /// Folder…", and why not when the session can have one only.
    fn also_menu(&self, mono: &gpui_kit::SharedString, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let refused = self.also_refused(cx);
        let enabled = refused.is_none();
        let check = |on: bool| {
            div().w(size(theme::ICON_SIZE)).flex().when(on, |c| {
                c.child(codicon(
                    Codicon::Check,
                    theme::ICON_SIZE_SMALL,
                    theme::PRIMARY,
                ))
            })
        };
        let dim = |r: gpui_kit::Stateful<gpui_kit::Div>| {
            r.when(!enabled, |r| {
                r.opacity(theme::DISABLED_OPACITY).cursor_default()
            })
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (i, folder) in self.also_rows().into_iter().enumerate() {
            let on = enabled && self.also.contains(&folder);
            let name = coris_agent::folders::name(&folder);
            let path = crate::settings_view::short_path(&folder);
            rows.push(
                dim(row(
                    ElementId::Name(format!("draft-also-{i}").into()),
                    false,
                ))
                .tab_index(0)
                .role(Role::MenuItemCheckBox)
                .aria_label(name.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .child(check(on))
                .child(name)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(mono.clone())
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(path),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.toggle_also(folder.clone(), window, cx)
                }))
                .test_support()
                .into_any_element(),
            );
        }
        rows.push(
            dim(row("draft-also-other", false))
                .tab_index(0)
                .role(Role::MenuItem)
                .child(check(false))
                .child("Another Folder\u{2026}")
                .when(enabled, |r| {
                    r.on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        let shell = this.shell.clone();
                        window.defer(cx, move |window, cx| {
                            shell
                                .update(cx, |s, cx| s.pick_draft_folder(window, cx))
                                .ok();
                        });
                    }))
                })
                .test_support()
                .into_any_element(),
        );
        rows.extend(refused.map(|why| {
            div()
                .id("draft-also-refused")
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_4))
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .aria_label(why.clone())
                .child(why)
                .test_support()
                .into_any_element()
        }));
        rows
    }

    fn menu(&self, picker: Picker, cx: &mut Context<Self>) -> AnyElement {
        let mono = Fonts::mono(cx);
        let mut menu = div()
            .id("draft-menu")
            .absolute()
            .top(size(theme::DRAFT_TOOLBAR_HEIGHT))
            .left(size(theme::SPACE_14))
            .w(size(theme::DRAFT_MENU_WIDTH))
            .max_h(size(theme::DRAFT_MENU_MAX_HEIGHT))
            .overflow_y_scroll()
            .p(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(theme::text(theme::TEXT_BASE));
        let filter = |placeholder: &'static str| {
            div()
                .id("draft-filter")
                .px(size(theme::SPACE_4))
                .pb(size(theme::SPACE_4))
                .child(Input::new(&self.filter).h(size(theme::FIELD_HEIGHT)))
                .aria_label(placeholder)
                .test_support()
        };
        match picker {
            // Drawn over its button.
            Picker::Model => return div().into_any_element(),
            Picker::Folder => {
                menu = menu
                    .child(filter("Search folders"))
                    .child(caption("FOLDERS IN THIS WORKSPACE"));
                let rows = self.folder_rows(cx);
                if rows.is_empty() {
                    menu = menu.child(
                        div()
                            .px(size(theme::SPACE_12))
                            .py(size(theme::SPACE_4))
                            .text_color(color(theme::MUTED))
                            .child("No matching folders"),
                    );
                }
                for index in rows {
                    let folder = &self.folders[index];
                    menu = menu.child(
                        row(
                            ElementId::Name(format!("draft-folder-{index}").into()),
                            index == self.folder,
                        )
                        .child(folder.name.clone())
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_size(theme::code(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(crate::settings_view::short_path(&folder.root)),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.open = None;
                            this.pick_folder(index, window, cx)
                        }))
                        .test_support(),
                    );
                }
                menu = menu
                    .child(separator())
                    .child(caption("ALSO WORK IN"))
                    .children(self.also_menu(&mono, cx));
                menu = menu.child(separator()).child(
                    row("draft-add-folder", false)
                        .child("Add Folder to Workspace\u{2026}")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open = None;
                            if let Some(shell) = this.shell.upgrade() {
                                shell.update(cx, |s, cx| s.pick_folder_to_add(window, cx));
                            }
                        }))
                        .test_support(),
                );
            }
            Picker::Where => {
                let folder = self
                    .current_folder()
                    .map(|f| f.name.clone())
                    .unwrap_or_default();
                let git = self.current_folder().is_some_and(|f| f.git);
                menu = menu
                    .child(
                        two_line(
                            "draft-where-worktree",
                            "New worktree",
                            "A separate copy and branch for this session".into(),
                            self.place == Where::Worktree,
                            git,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_where(Where::Worktree, cx)
                        }))
                        .test_support(),
                    )
                    .child(
                        two_line(
                            "draft-where-folder",
                            "Folder itself",
                            format!("Works in {folder}, on the branch you choose"),
                            self.place == Where::Folder,
                            true,
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_where(Where::Folder, cx)
                        }))
                        .test_support(),
                    );
            }
            Picker::Branch => {
                menu = menu.child(filter("Filter branches"));
                let chosen = match self.place {
                    Where::Worktree => self.base.clone(),
                    Where::Folder => self.work_on.clone(),
                };
                if self.place == Where::Worktree {
                    menu = menu.child(caption("NEW BRANCH FOR THE WORKTREE")).child(
                        div()
                            .px(size(theme::SPACE_8))
                            .pb(size(theme::SPACE_6))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .id("branch-field")
                                    .flex_1()
                                    .font_family(mono.clone())
                                    .child(Input::new(&self.branch).h(size(theme::FIELD_HEIGHT)))
                                    .test_support(),
                            )
                            .child(div().text_color(color(theme::MUTED)).child("from")),
                    );
                }
                let default = self.current_folder().and_then(|f| f.default_branch.clone());
                let rows = self.branch_rows(cx);
                menu = menu.child(caption("BRANCHES"));
                for name in rows {
                    let tag = if default.as_ref() == Some(&name) {
                        "default"
                    } else {
                        ""
                    };
                    let pick = name.clone();
                    menu = menu.child(
                        row(
                            ElementId::Name(format!("draft-branch-{name}").into()),
                            chosen.as_ref() == Some(&name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .font_family(mono.clone())
                                .text_size(theme::code(theme::TEXT_SM))
                                .child(name),
                        )
                        .child(
                            div()
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::MUTED))
                                .child(tag),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick_branch(&pick, cx)
                        }))
                        .test_support(),
                    );
                }
            }
            Picker::Agent => {
                for card in &self.cards {
                    let id = card.id.clone();
                    let installing = self.installing.as_ref() == Some(&card.id);
                    let tag = if installing {
                        "Installing\u{2026}"
                    } else if card.found {
                        ""
                    } else {
                        "Not installed"
                    };
                    let mut item = row(
                        ElementId::Name(format!("draft-agent-{}", card.id).into()),
                        self.agent.as_ref() == Some(&card.id),
                    )
                    .when(!card.found, |r| {
                        r.text_color(color(theme::SUBTLE)).cursor_default()
                    })
                    .child(div().flex_1().child(card.name.clone()))
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(tag),
                    )
                    .when(card.found, |r| {
                        r.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            this.pick_agent(&id, cx)
                        }))
                    });
                    if card.found && AdapterUpdates::has_offer(&card.id, cx) {
                        item = item.child(
                            div()
                                .id(ElementId::Name(
                                    format!("draft-agent-{}-update", card.id).into(),
                                ))
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::PRIMARY))
                                .child("Update available")
                                .test_support(),
                        );
                    }
                    if card.installable && !card.found && !installing {
                        let id = card.id.clone();
                        item = item.child(
                            chip()
                                .id(ElementId::Name(format!("agent-install-{}", card.id).into()))
                                .cursor_pointer()
                                .child("Install")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.install(id.clone(), window, cx)
                                }))
                                .test_support(),
                        );
                    }
                    menu = menu.child(item.test_support());
                    if let Some((failed, output)) = &self.install_error
                        && *failed == card.id
                    {
                        menu = menu.child(
                            div()
                                .id("agent-install-error")
                                .px(size(theme::SPACE_12))
                                .font_family(mono.clone())
                                .text_size(theme::code(theme::TEXT_SM))
                                .text_color(color(theme::DANGER))
                                .child(output.clone())
                                .test_support(),
                        );
                    }
                }
                menu = menu.child(separator()).child(
                    row("draft-add-agent", false)
                        .child("Add Agent\u{2026}")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.open = None;
                            if let Some(shell) = this.shell.upgrade() {
                                shell.update(cx, |s, cx| s.open_agent_settings(cx));
                            }
                        }))
                        .test_support(),
                );
            }
            Picker::Attempt(i) => {
                for card in self.cards.iter().filter(|c| c.found) {
                    let id = card.id.clone();
                    menu = menu.child(
                        row(
                            ElementId::Name(format!("draft-attempt-{i}-{}", card.id).into()),
                            self.attempts.get(i) == Some(&card.id),
                        )
                        .child(card.name.clone())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.pick_attempt_agent(i, &id, cx)
                        }))
                        .test_support(),
                    );
                }
            }
            Picker::RunAs => {
                let card = self.card().cloned();
                menu = menu
                    .child(
                        two_line(
                            "draft-run-chat",
                            "Chat",
                            "Native chat, with approvals and diff review".into(),
                            self.run_as == RunMode::Chat,
                            card.as_ref().is_some_and(|c| c.chat),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_run_as(RunMode::Chat, cx)
                        }))
                        .test_support(),
                    )
                    .child(
                        two_line(
                            "draft-run-terminal",
                            "Terminal",
                            "The agent\u{2019}s own CLI, in a terminal tab".into(),
                            self.run_as == RunMode::Terminal,
                            card.as_ref().is_some_and(|c| c.terminal),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.pick_run_as(RunMode::Terminal, cx)
                        }))
                        .test_support(),
                    );
            }
        }
        menu.test_support().into_any_element()
    }
}

fn separator() -> impl IntoElement {
    div()
        .h(gpui_kit::px(1.))
        .my(size(theme::SPACE_4))
        .bg(color(theme::BORDER_STRONG))
}

impl Render for NewSession {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = self.card().cloned();
        let chat_font_size = self.shell.upgrade().map_or(theme::TEXT_MESSAGE, |shell| {
            shell.read(cx).agents.read(cx).chat_font_size
        });
        let folder = self.current_folder().cloned();
        let folder_name = folder.as_ref().map(|f| f.name.clone()).unwrap_or_default();
        let branch_name = match self.place {
            Where::Worktree => self.branch.read(cx).value().to_string(),
            Where::Folder => self.work_on.clone().unwrap_or_default(),
        };
        let toggle = |picker: Picker| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.toggle(picker, window, cx)
            })
        };
        let toolbar = div()
            .ml(size(theme::SPACE_10))
            .h(size(theme::DRAFT_TOOLBAR_HEIGHT))
            .px(size(theme::SPACE_4))
            .pt(size(theme::SPACE_4))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_2))
            .bg(color(theme::PANEL))
            .border_1()
            .border_b_0()
            .border_color(color(theme::BORDER_STRONG))
            .rounded_t(size(theme::RADIUS_CARD))
            .text_size(theme::text(theme::TEXT_TAB))
            .child(
                pill("draft-folder", self.open == Some(Picker::Folder))
                    .child(codicon(
                        Codicon::Folder,
                        theme::DRAFT_PILL_ICON,
                        theme::MUTED,
                    ))
                    .child(folder_name.clone())
                    .map(|p| match self.also_in_use(cx).len() {
                        0 => p.aria_label(folder_name.clone()),
                        n => p
                            .aria_label(format!("{folder_name} +{n}"))
                            .child(div().text_color(color(theme::MUTED)).child(format!("+{n}"))),
                    })
                    .on_click(toggle(Picker::Folder))
                    .test_support(),
            )
            .child(
                pill("draft-where", self.open == Some(Picker::Where))
                    .child(codicon(
                        Codicon::ListTree,
                        theme::DRAFT_PILL_ICON,
                        theme::MUTED,
                    ))
                    .child(match self.place {
                        Where::Worktree => "New worktree",
                        Where::Folder => "Folder itself",
                    })
                    .on_click(toggle(Picker::Where))
                    .test_support(),
            )
            .when(folder.as_ref().is_some_and(|f| f.git), |bar| {
                bar.child(
                    pill("draft-branch", self.open == Some(Picker::Branch))
                        .child(codicon(
                            Codicon::GitBranch,
                            theme::DRAFT_PILL_ICON,
                            theme::MUTED,
                        ))
                        .child(branch_name)
                        .on_click(toggle(Picker::Branch))
                        .test_support(),
                )
            })
            .child(
                div()
                    .w(gpui_kit::px(1.))
                    .h(size(theme::SPACE_14))
                    .mx(size(theme::SPACE_4))
                    .bg(color(theme::BORDER_STRONG)),
            )
            .child(
                pill("draft-agent", self.open == Some(Picker::Agent))
                    .child(crate::widgets::dot(theme::AGENT, theme::DRAFT_AGENT_DOT))
                    .child(card.as_ref().map(|c| c.name.clone()).unwrap_or_default())
                    .on_click(toggle(Picker::Agent))
                    .test_support(),
            )
            .children(self.attempts.iter().enumerate().map(|(i, id)| {
                let name = self
                    .cards
                    .iter()
                    .find(|c| &c.id == id)
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                pill(
                    ElementId::Name(format!("draft-attempt-{i}").into()),
                    self.open == Some(Picker::Attempt(i)),
                )
                .child(crate::widgets::dot(theme::AGENT, theme::DRAFT_AGENT_DOT))
                .child(name)
                .child(
                    div()
                        .id(ElementId::Name(format!("draft-attempt-remove-{i}").into()))
                        .px(size(theme::SPACE_2))
                        .rounded(size(theme::RADIUS_ICON_BUTTON))
                        .cursor_pointer()
                        .hover(|b| b.bg(color(theme::BORDER_STRONG)))
                        .aria_label("Remove")
                        .child(codicon(
                            Codicon::Close,
                            theme::DRAFT_PILL_ICON,
                            theme::MUTED,
                        ))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.remove_attempt(i, cx)
                        }))
                        .test_support(),
                )
                .on_click(toggle(Picker::Attempt(i)))
                .test_support()
            }))
            .when(
                self.attempts.len() + 1 < coris_agent::attempts::MAX_ATTEMPTS,
                |bar| {
                    let enabled = self.place == Where::Worktree;
                    bar.child(
                        pill("draft-add-attempt", false)
                            .text_color(color(theme::MUTED))
                            .child("+ agent")
                            .when(!enabled, |p| {
                                p.opacity(theme::DISABLED_OPACITY).cursor_default().tooltip(
                                    |window, cx| {
                                        Tooltip::new("Several attempts need a worktree each")
                                            .build(window, cx)
                                    },
                                )
                            })
                            .when(enabled, |p| {
                                p.on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.add_attempt(cx)),
                                )
                            })
                            .test_support(),
                    )
                },
            )
            .child(
                pill("draft-run", self.open == Some(Picker::RunAs))
                    .child(codicon(
                        match self.run_as {
                            RunMode::Chat => Codicon::Comment,
                            RunMode::Terminal => Codicon::Terminal,
                        },
                        theme::DRAFT_PILL_ICON,
                        theme::MUTED,
                    ))
                    .child(match self.run_as {
                        RunMode::Chat => "Chat",
                        RunMode::Terminal => "Terminal",
                    })
                    .on_click(toggle(Picker::RunAs))
                    .test_support(),
            );
        let can_send = card.as_ref().is_some_and(|c| c.found)
            && folder.is_some()
            && !self.busy
            && (!self.task.read(cx).value().trim().is_empty() || !self.attachments.is_empty());
        let model = self.model_control(cx);
        // The mode a chat starts in, as text (`048` US4).
        let mode = match (self.run_as, &folder, self.shell.upgrade()) {
            (RunMode::Chat, Some(folder), Some(shell)) => Some(
                crate::permissions_view::mode_label(shell.read(cx).default_mode(&folder.root)),
            ),
            _ => None,
        };
        let composer = div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_10))
            .pt(size(theme::SPACE_12))
            .px(size(theme::SPACE_12))
            .pb(size(theme::SPACE_8))
            .rounded(size(theme::DRAFT_COMPOSER_RADIUS))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::PANEL))
            .relative()
            .when(self.commands_open, |this| {
                let listed = self.listed(cx);
                let refs: Vec<&SlashCommand> = listed.iter().collect();
                let agent = card.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                let draft = cx.entity().downgrade();
                this.child(commands_popup(commands_menu(
                    &refs,
                    self.command_pick,
                    &self.command_scroll,
                    format!("Commands and skills {agent} offers in this folder."),
                    std::rc::Rc::new(move |i, window, cx| {
                        draft
                            .update(cx, |this, cx| this.pick_command(Some(i), window, cx))
                            .ok();
                    }),
                )))
            })
            .children(self.suggested_line(cx))
            .children(self.attachment_chips(cx))
            .child(
                div()
                    .id("task-field")
                    .when(self.commands_open, |this| this.key_context("Commands"))
                    .on_action(
                        cx.listener(|this, _: &CommandUp, _, cx| this.move_command_pick(-1, cx)),
                    )
                    .on_action(
                        cx.listener(|this, _: &CommandDown, _, cx| this.move_command_pick(1, cx)),
                    )
                    .on_action(cx.listener(|this, _: &PickCommand, window, cx| {
                        this.pick_command(None, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &CompleteCommand, window, cx| {
                        this.pick_command(None, window, cx)
                    }))
                    .on_action(cx.listener(|this, _: &CloseCommands, _, cx| {
                        this.commands_open = false;
                        cx.notify();
                    }))
                    .child(styled_input(
                        Textarea::new(&self.task)
                            .on_paste({
                                let draft = cx.entity().downgrade();
                                move |item, _, cx| {
                                    draft
                                        .update(cx, |this, cx| this.paste(item, cx))
                                        .unwrap_or(false)
                                }
                            })
                            .appearance(false)
                            .token(|ctx, _, _| {
                                crate::mention_menu::token_element(
                                    ctx.token(),
                                    ctx.is_selected(),
                                    &Default::default(),
                                )
                            }),
                        chat_font_size,
                    ))
                    .test_support(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_TAB))
                    .whitespace_nowrap()
                    .child(
                        div()
                            .id("draft-attach")
                            .size(size(theme::DRAFT_ATTACH_SIZE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .cursor_pointer()
                            .hover(|b| b.bg(color(theme::ELEVATED)))
                            .aria_label("Attach")
                            .tooltip(|window, cx| Tooltip::new("Attach").build(window, cx))
                            .child(codicon(Codicon::Add, theme::DRAFT_ICON, theme::MUTED))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.pick_attachments(window, cx)
                            }))
                            .test_support(),
                    )
                    .children(mode.map(|mode| {
                        div()
                            .id("draft-mode")
                            .h(size(theme::DRAFT_ATTACH_SIZE))
                            .px(size(theme::SPACE_6))
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_6))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .aria_label(mode)
                            .child(codicon(
                                Codicon::Shield,
                                theme::DRAFT_PILL_ICON,
                                theme::MUTED,
                            ))
                            .child(mode)
                            .test_support()
                    }))
                    .child(div().flex_1())
                    .child(model)
                    .child(
                        div()
                            .id("draft-send")
                            .h(size(theme::DRAFT_SEND_SIZE))
                            .min_w(size(theme::DRAFT_SEND_SIZE))
                            .when(!self.attempts.is_empty(), |b| {
                                b.px(size(theme::SPACE_8)).gap(size(theme::SPACE_4))
                            })
                            .ml(size(theme::SPACE_6))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(size(theme::RADIUS_BUTTON))
                            .bg(color(theme::fill(theme::AGENT)))
                            .tooltip(|window, cx| {
                                Tooltip::new("Start session (Enter)").build(window, cx)
                            })
                            .when(!can_send, |b| b.opacity(theme::DISABLED_OPACITY))
                            .when(can_send, |b| {
                                b.cursor_pointer().on_click(cx.listener(
                                    |this, _: &ClickEvent, window, cx| this.start(window, cx),
                                ))
                            })
                            .when(self.attempts.is_empty(), |b| {
                                b.child(codicon(
                                    Codicon::ArrowUp,
                                    theme::DRAFT_ICON,
                                    theme::ON_FILL,
                                ))
                            })
                            .when(!self.attempts.is_empty(), |b| {
                                let text = if self.attempts.len() == 1 {
                                    "Start both"
                                } else {
                                    "Start all"
                                };
                                b.text_color(color(theme::ON_FILL))
                                    .aria_label(text)
                                    .child(text)
                            })
                            .test_support(),
                    ),
            );
        let mut notes = div()
            .mt(size(theme::SPACE_10))
            .px(size(theme::SPACE_12))
            .flex()
            .flex_col()
            .items_center()
            .gap(size(theme::SPACE_4))
            .text_size(theme::text(theme::TEXT_SM))
            .child(
                div()
                    .id("new-session-summary")
                    .text_color(color(theme::MUTED))
                    .aria_label(self.summary(cx))
                    .child(self.summary(cx))
                    .test_support(),
            );
        // The MCP servers the session will get (`051` US5.4).
        let servers = match (folder.as_ref(), self.shell.upgrade()) {
            (Some(folder), Some(shell)) => shell.read(cx).mcp_chips(&folder.root, cx),
            _ => Vec::new(),
        };
        if !servers.is_empty() {
            notes = notes.child(
                div()
                    .id("new-session-mcp")
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .items_center()
                    .gap(size(theme::SPACE_4))
                    .text_color(color(theme::MUTED))
                    .child("MCP")
                    .children(servers.into_iter().enumerate().map(|(i, (name, folder))| {
                        let label = match folder {
                            Some(folder) => format!("{name} ({folder})"),
                            None => name,
                        };
                        chip()
                            .id(gpui_kit::SharedString::from(format!("new-session-mcp-{i}")))
                            .gap(size(theme::SPACE_4))
                            .child(codicon(
                                Codicon::Server,
                                theme::ICON_SIZE_SMALL,
                                theme::MUTED,
                            ))
                            .child(label.clone())
                            .aria_label(label)
                            .test_support()
                    }))
                    .test_support(),
            );
        }
        let shared = |f: &PathBuf| {
            let shell = self.shell.upgrade();
            shell.is_some_and(|s| s.read(cx).agents.read(cx).works_there(f, None))
        };
        if self.place == Where::Folder && folder.as_ref().is_some_and(|f| f.shared)
            || self.also_in_use(cx).iter().any(shared)
        {
            notes = notes.child(
                div()
                    .id("shared-warning")
                    .text_color(color(theme::WARNING))
                    .child("Another session already works in this folder\u{2019}s working copy.")
                    .test_support(),
            );
        }
        if let Some(error) = &self.error {
            notes = notes.child(
                div()
                    .id("new-session-error")
                    .text_color(color(theme::DANGER))
                    .child(error.clone())
                    .test_support(),
            );
        }
        let open = self.open;
        div()
            .id("new-session-draft")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .px(size(theme::DRAFT_SIDE_PADDING))
            .text_size(theme::text(theme::TEXT_BASE))
            .text_color(color(theme::FOREGROUND))
            .child(div().flex_1())
            .child(
                div()
                    .id("draft-heading")
                    .mb(size(theme::DRAFT_HEADING_GAP))
                    .text_size(theme::text(theme::DRAFT_HEADING_SIZE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .whitespace_nowrap()
                    .child(self.heading())
                    .test_support(),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(theme::chat_width())
                    .flex()
                    .flex_col()
                    .children(self.refused.as_ref().map(|refused| {
                        let agent = self.card().map(|c| c.name.clone()).unwrap_or_default();
                        refused_line(
                            &agent,
                            refused,
                            cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_model(window, cx)
                            }),
                            None::<fn(&ClickEvent, &mut Window, &mut App)>,
                        )
                    }))
                    .children(self.untrusted_line(cx))
                    .children(self.own_line(cx))
                    .child(div().flex().child(toolbar))
                    .child(composer)
                    .child(notes)
                    .children(
                        open.filter(|p| *p != Picker::Model)
                            .map(|picker| self.menu(picker, cx)),
                    ),
            )
            .child(div().flex_grow(1.6).flex_basis(gpui_kit::px(0.)))
            .test_support()
    }
}
