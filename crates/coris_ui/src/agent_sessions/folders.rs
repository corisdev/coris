//! The folders a session works in beside its own (`085` US4): what the
//! window knows of them, adding and removing one, and what the composer
//! shows of it. Only the user adds a folder, in Coris (FR-014).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_agent::permissions::{PermissionLayer, Policy};
use coris_agent::{AgentCaps, FolderChange, RunMode, SessionId, SessionInfo, SessionWorkdir};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    Window, deferred, div,
};

use super::{AgentSessions, SessionView};
use crate::Shell;
use crate::composer::{self, ComposerMenu, FolderParts};
use crate::icons::{Codicon, codicon};
use crate::settings_view::short_path;
use crate::theme::{self, color, size};
use crate::toast::{self, Toast};
use crate::widgets::Fonts;

/// An added folder, as the window sees it: whether it is trusted, and what
/// its settings make stricter.
#[derive(Debug, Clone)]
pub struct AddedFolder {
    pub trusted: bool,
    pub layer: PermissionLayer,
    /// The user's answers for what it brings (`091`).
    pub answers: coris_project::brings::Answers,
}

/// What to do with a folder that may be added.
type OnChecked = Rc<dyn Fn(&mut Shell, PathBuf, &mut Window, &mut Context<Shell>)>;

/// "Gemini CLI works in one folder only".
pub(crate) fn one_folder_only(agent: &str) -> String {
    format!("{agent} works in one folder only")
}

impl SessionView {
    /// The added folders once the change that waits is made.
    pub fn folders_next(&self) -> &[PathBuf] {
        self.folders_waiting
            .as_deref()
            .unwrap_or(&self.info.extra_folders)
    }

    /// The added folders, those that wait to leave or to come too.
    fn folders_known(&self) -> impl Iterator<Item = &PathBuf> {
        let coming = self.folders_waiting.iter().flatten();
        self.info.extra_folders.iter().chain(coming)
    }

    /// Something runs that a change of the folders would end.
    fn works_in_background(&self) -> bool {
        self.tasks.running_count() > 0 || !self.conversation.running_subagents().is_empty()
    }
}

impl AgentSessions {
    pub(super) fn trusts(&self, folder: &Path) -> bool {
        self.added.get(folder).is_some_and(|a| a.trusted)
    }

    /// Every folder added to a session of this window.
    pub fn added_folders(&self) -> BTreeSet<PathBuf> {
        self.sessions
            .iter()
            .flat_map(SessionView::folders_known)
            .cloned()
            .collect()
    }

    /// What the window knows of the added folders now. One that is no
    /// longer trusted leaves the sessions that are open: its files at once
    /// (`085` FR-015).
    pub fn set_added_folders(&mut self, added: BTreeMap<PathBuf, AddedFolder>) {
        self.added = added;
        let side = self.side.values().map(|s| &s.view);
        for session in self.sessions.iter().chain(side) {
            if !session.info.connected || session.folders_known().all(|f| self.trusts(f)) {
                continue;
            }
            if let Some((process, _)) = self.processes.get(&session.info.agent_id) {
                let kept = session.folders_next().iter().filter(|f| self.trusts(f));
                let kept = kept.cloned().collect();
                process.set_folders(&session.info.id, kept, FolderChange::Untrusted);
            }
        }
    }

    /// The added folders count as the session's own, and their settings
    /// hold where they are stricter.
    pub(super) fn add_to_policy(&self, id: &SessionId, policy: &mut Policy) {
        let Some(session) = self.session(id) else {
            return;
        };
        for folder in session.folders_known() {
            if let Some(added) = self.added.get(folder).filter(|a| a.trusted) {
                policy.add_folder(folder.clone(), &added.layer);
            }
        }
    }

    /// Hands the session its added folders before it is opened, without
    /// those that are gone or no longer trusted: the line that names them
    /// (`085` US4.7).
    pub(super) fn send_folders(&mut self, id: &SessionId) -> Option<String> {
        let session = self.session(id)?;
        let folders = session.folders_next().to_vec();
        let (there, gone): (Vec<_>, Vec<_>) = folders.into_iter().partition(|f| f.is_dir());
        let (kept, untrusted): (Vec<_>, Vec<_>) = there.into_iter().partition(|f| self.trusts(f));
        let (declined, kept): (Vec<_>, Vec<_>) =
            kept.into_iter().partition(|f| session.declined.contains(f));
        if let Some(process) = self.process_of(id) {
            process.set_folders(id, kept.clone(), FolderChange::WhenQuiet);
        }
        let session = self.session_mut(id)?;
        session.info.extra_folders = kept;
        session.folders_waiting = None;
        let line = coris_agent::folders::left_out(&gone, &untrusted, &declined);
        if line.is_some() {
            self.dirty.insert(id.clone());
        }
        line
    }

    pub(super) fn note_folder_caps(&mut self, agent: String, caps: AgentCaps) {
        if caps.folders {
            self.one_folder.remove(&agent);
        } else {
            self.one_folder.insert(agent);
        }
    }

    /// The agent said what it offers: one that works in one folder only has
    /// no others.
    pub(super) fn folder_caps(&mut self, id: &SessionId, caps: AgentCaps) {
        let Some(session) = self.session_mut(id) else {
            return;
        };
        let (agent, name) = (
            session.info.agent_id.clone(),
            session.info.agent_name.clone(),
        );
        let had = !caps.folders && !std::mem::take(&mut session.info.extra_folders).is_empty();
        self.note_folder_caps(agent, caps);
        if had && let Some(process) = self.process_of(id) {
            process.set_folders(id, Vec::new(), FolderChange::WhenQuiet);
            process.tell_folders(id, format!("{}.", one_folder_only(&name)));
            self.dirty.insert(id.clone());
        }
    }

    /// Whether the agent said that it works in one folder only.
    pub fn works_in_one_folder(&self, agent: &str) -> bool {
        self.one_folder.contains(agent)
    }

    /// Another session that goes on works in `folder` itself.
    pub fn works_there(&self, folder: &Path, except: Option<&SessionId>) -> bool {
        self.sessions.iter().any(|s| {
            Some(&s.info.id) != except
                && !s.info.state.is_ended()
                && matches!(&s.info.workdir, SessionWorkdir::Project(dir)
                    if dir.canonicalize().is_ok_and(|dir| dir == folder))
        })
    }

    pub(super) fn folders_changed(&mut self, id: &SessionId) {
        if let Some(session) = self.session(id) {
            self.send_policy(&session.info);
        }
    }

    /// The session works in `folders` from now on. One that is not open
    /// with its agent gets them when it is.
    pub fn change_folders(
        &mut self,
        id: &SessionId,
        folders: Vec<PathBuf>,
        change: FolderChange,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session(id) else {
            return;
        };
        let open = session.info.connected && !session.info.state.is_ended();
        match self.process_of(id).filter(|_| open) {
            Some(process) => {
                self.tell_again(id, folders.clone());
                process.set_folders(id, folders, change)
            }
            None => {
                if let Some(session) = self.session_mut(id) {
                    session.info.extra_folders = folders;
                }
                self.dirty.insert(id.clone());
            }
        }
        cx.notify();
    }

    /// Cancel on "web is added after this turn".
    pub fn keep_folders(&self, id: &SessionId) {
        if let Some(process) = self.process_of(id) {
            process.keep_folders(id);
        }
    }
}

impl Shell {
    /// Reads again whether the added folders are trusted and what their
    /// settings hold; `coming` are about to be added.
    pub(crate) fn refresh_added_folders(&mut self, coming: &[PathBuf], cx: &mut Context<Self>) {
        let mut folders = self.agents.read(cx).added_folders();
        folders.extend(coming.iter().cloned());
        let added = folders
            .into_iter()
            .map(|folder| {
                let trusted = self.is_trusted_folder(&folder);
                let layer = self.added_layer(&folder);
                let answers = self.answers_for(&folder);
                let added = AddedFolder {
                    trusted,
                    layer,
                    answers,
                };
                (folder, added)
            })
            .collect();
        self.agents.update(cx, |a, _| a.set_added_folders(added));
    }

    /// Runs `then` with the real path of `path`, once the folder may be
    /// added to a session of `own` with `added` and the user trusts it.
    fn check_folder(
        &mut self,
        (own, added): (&Path, &[PathBuf]),
        path: &Path,
        agent: &str,
        then: OnChecked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let real = match coris_agent::folders::check(own, added, path) {
            Ok(real) => real,
            Err(refused) => {
                let name = coris_agent::folders::name(path);
                let text = format!("{name} was not added. {refused}.");
                return toast::show(Toast::error(text), window, cx);
            }
        };
        if self.is_trusted_folder(&real) {
            return then(self, real, window, cx);
        }
        let name = coris_agent::folders::name(&real);
        let words = crate::dialog::trust_folder(&name, agent);
        let folder = real.clone();
        let then = Rc::new(
            move |this: &mut Shell, window: &mut Window, cx: &mut Context<Shell>| {
                then(this, real.clone(), window, cx)
            },
        );
        self.ask_trust(vec![folder], words, then, window, cx);
    }

    /// "Another Folder…" in the draft: a folder it does not list yet.
    pub(crate) fn pick_draft_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_directory(false, window, cx, |this, path, window, cx| {
            this.add_draft_folder(&path, window, cx)
        });
    }

    /// The draft's session also works in `path`.
    pub(crate) fn add_draft_folder(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.draft.clone() else {
            return;
        };
        let (own, agent, added) = {
            let draft = draft.read(cx);
            let Some(own) = draft.folder_root().cloned() else {
                return;
            };
            (own, draft.agent_name(), draft.also.clone())
        };
        let then = Rc::new(
            move |_: &mut Shell, real: PathBuf, _: &mut Window, cx: &mut Context<Shell>| {
                draft.update(cx, |d, cx| d.also_work_in(real, cx));
            },
        );
        self.check_folder((&own, &added), path, &agent, then, window, cx);
    }

    /// "Add Folder…" in a session's list of folders.
    fn pick_session_folder(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.clone();
        let picked = crate::folder_dialog::pick(false, self.state.clone(), Some(window), cx);
        cx.spawn_in(window, async move |this, cx| {
            let paths = picked.await;
            this.update_in(cx, |this, window, cx| {
                for path in paths {
                    this.add_session_folder(&id, &path, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The session also works in `path`: after the turn, when one runs.
    pub(crate) fn add_session_folder(
        &mut self,
        id: &SessionId,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((own, added, agent)) = self.agents.read(cx).session(id).map(|s| {
            let own = s.info.workdir.dir().to_path_buf();
            (own, s.folders_next().to_vec(), s.info.agent_name.clone())
        }) else {
            return;
        };
        let id = id.clone();
        let then = Rc::new(
            move |this: &mut Shell, real: PathBuf, _: &mut Window, cx: &mut Context<Shell>| {
                this.refresh_added_folders(std::slice::from_ref(&real), cx);
                this.agents.update(cx, |a, cx| {
                    let Some(now) = a.session(&id).map(|s| s.folders_next().to_vec()) else {
                        return;
                    };
                    let folders = coris_agent::folders::with(&now, real);
                    a.change_folders(&id, folders, FolderChange::WhenQuiet, cx);
                });
            },
        );
        self.check_folder((&own, &added), path, &agent, then, window, cx);
    }

    /// "Remove from Session".
    fn remove_session_folder(&mut self, id: &SessionId, folder: &Path, cx: &mut Context<Self>) {
        self.agents.update(cx, |a, cx| {
            let Some(mut folders) = a.session(id).map(|s| s.folders_next().to_vec()) else {
                return;
            };
            folders.retain(|f| f != folder);
            a.change_folders(id, folders, FolderChange::WhenQuiet, cx);
        });
    }

    /// "Add Now": asks first, and names what ends.
    fn change_folders_now(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let agents = self.agents.read(cx);
        let Some(session) = agents.session(id) else {
            return;
        };
        let Some(waiting) = session.folders_waiting.clone() else {
            return;
        };
        let words = NowWords::of(&session.info.extra_folders, &waiting);
        let names: Vec<String> = session
            .tasks
            .running()
            .iter()
            .map(|t| t.name.clone())
            .chain(
                session
                    .conversation
                    .running_subagents()
                    .iter()
                    .map(|c| c.title.clone()),
            )
            .collect();
        let (id, agents) = (id.clone(), self.agents.clone());
        let go = Rc::new(move |_: &mut Window, cx: &mut App| {
            let waiting = waiting.clone();
            agents.update(cx, |a, cx| {
                a.change_folders(&id, waiting, FolderChange::Now, cx)
            });
        });
        let ending = coris_agent::ending(&names);
        crate::dialog::folders_now(&words.what, words.button, ending, go, window, cx);
    }

    /// "Add Folder to Session…": the folders of the draft or of the session
    /// shown.
    pub(crate) fn open_folders(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_center(crate::CenterTab::Chat, cx);
        if let Some(draft) = self.draft.clone().filter(|_| self.draft_shown(cx)) {
            draft.update(cx, |d, cx| {
                d.open = None;
                d.toggle(crate::new_session::Picker::Folder, window, cx)
            });
        } else if let Some(id) = self.agents.read(cx).selected_id().cloned() {
            self.agents.update(cx, |a, cx| {
                if let Some(s) = a.session_mut(&id) {
                    s.menu = Some(ComposerMenu::Folders);
                }
                cx.notify();
            });
        }
    }

    /// Whether [`Self::open_folders`] has something to open, or why not.
    pub(crate) fn can_open_folders(&self, cx: &App) -> Result<(), &'static str> {
        if self.draft_shown(cx) {
            return Ok(());
        }
        let agents = self.agents.read(cx);
        match agents.selected() {
            Some(s) if s.info.run_mode != RunMode::Chat || s.info.read_only => {
                Err("the session is not a chat")
            }
            Some(s) if agents.works_in_one_folder(&s.info.agent_id) => {
                Err("its agent works in one folder only")
            }
            Some(_) => Ok(()),
            None => Err("no session is open"),
        }
    }
}

/// "Add web" and "Add Now", or "Remove".
struct NowWords {
    what: String,
    button: &'static str,
}

impl NowWords {
    fn of(now: &[PathBuf], next: &[PathBuf]) -> Self {
        let of = |a: &[PathBuf], b: &[PathBuf]| -> Vec<PathBuf> {
            a.iter().filter(|f| !b.contains(f)).cloned().collect()
        };
        let (added, removed) = (of(next, now), of(now, next));
        let names = coris_agent::folders::names;
        match (added.is_empty(), removed.is_empty()) {
            (false, true) => NowWords {
                what: format!("Add {}", names(&added)),
                button: "Add Now",
            },
            (true, false) => NowWords {
                what: format!("Remove {}", names(&removed)),
                button: "Remove Now",
            },
            _ => NowWords {
                what: "Change the folders".into(),
                button: "Change Now",
            },
        }
    }
}

/// "Edits in web go straight into that folder, not into a worktree.
/// Checkpoints do not cover it."
fn footer(worktree: bool, added: &[PathBuf]) -> String {
    let names = coris_agent::folders::names(added);
    let one = added.len() == 1;
    if worktree {
        let (there, them) = if one {
            ("that folder", "it")
        } else {
            ("those folders", "them")
        };
        format!(
            "Edits in {names} go straight into {there}, not into a worktree. \
             Checkpoints do not cover {them}."
        )
    } else {
        format!("Checkpoints do not cover {names}.")
    }
}

/// "web is added after this turn" over the composer, while the change waits
/// (`085` US4.4).
pub(crate) fn waiting_line(
    agents: &AgentSessions,
    id: &SessionId,
    cx: &Context<Shell>,
) -> Option<AnyElement> {
    let session = agents.session(id)?;
    let waiting = session.folders_waiting.as_ref()?;
    let info = &session.info;
    let turn = info.state.is_live_turn();
    if !turn && !session.works_in_background() {
        return None;
    }
    let text = coris_agent::folders::waiting(&info.extra_folders, waiting, turn);
    // A folder that is no longer trusted leaves whatever the user says.
    let own_choice = session.folders_known().all(|f| agents.trusts(f));
    let (keep, now) = (id.clone(), id.clone());
    Some(
        div()
            .w_full()
            .max_w(theme::chat_width())
            .px(size(theme::SPACE_24))
            .child(
                div()
                    .id("folders-waiting")
                    .mb(size(theme::SPACE_6))
                    .px(size(theme::SPACE_14))
                    .py(size(theme::SPACE_10))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .rounded(size(theme::RADIUS_CARD))
                    .bg(color(theme::ELEVATED))
                    .role(Role::Status)
                    .aria_label(text.clone())
                    .child(crate::widgets::spinning(
                        codicon(Codicon::Loading, theme::ICON_SIZE, theme::PRIMARY),
                        "folders-waiting-icon",
                    ))
                    .child(div().flex_1().min_w_0().child(text))
                    .when(!turn && own_choice, |line| {
                        let words = NowWords::of(&info.extra_folders, waiting);
                        line.child(
                            crate::chat::link("folders-now".into(), words.button)
                                .tab_index(0)
                                .role(Role::Button)
                                .whitespace_nowrap()
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.change_folders_now(&now, window, cx)
                                }))
                                .test_support(),
                        )
                    })
                    .when(own_choice, |line| {
                        line.child(
                            crate::chat::link("folders-keep".into(), "Cancel")
                                .tab_index(0)
                                .role(Role::Button)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.agents.read(cx).keep_folders(&keep)
                                }))
                                .test_support(),
                        )
                    })
                    .test_support(),
            )
            .into_any_element(),
    )
}

/// What the folders add to the composer: the "+" menu, the list of folders,
/// and "2 folders" once there is more than one.
pub(crate) fn parts(
    agents: &AgentSessions,
    id: &SessionId,
    side: bool,
    cx: &Context<Shell>,
) -> FolderParts {
    let Some(session) = agents.session(id) else {
        return FolderParts::default();
    };
    let info = &session.info;
    let refused = agents
        .works_in_one_folder(&info.agent_id)
        .then(|| one_folder_only(&info.agent_name));
    let chip = (!info.extra_folders.is_empty()).then(|| chip(info, session.menu, cx));
    let menu = match session.menu {
        Some(ComposerMenu::Plus) if !side => Some(plus_menu(id, refused, cx)),
        Some(ComposerMenu::Folders) if !side => Some(list(agents, session, cx)),
        _ => None,
    };
    FolderParts {
        chip: chip.filter(|_| !side),
        menu,
    }
}

fn chip(info: &SessionInfo, menu: Option<ComposerMenu>, cx: &Context<Shell>) -> AnyElement {
    let text = format!("{} folders", info.extra_folders.len() + 1);
    let toggle = info.id.clone();
    composer::control()
        .id("composer-folders")
        .cursor_pointer()
        .tab_index(0)
        .role(Role::Button)
        .aria_label(text.clone())
        .when(menu == Some(ComposerMenu::Folders), |c| {
            c.bg(color(theme::ELEVATED))
        })
        .hover(|c| c.bg(color(theme::ELEVATED)))
        .child(codicon(
            Codicon::Folder,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .child(text)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.toggle_composer_menu(&toggle, ComposerMenu::Folders, cx)
        }))
        .test_support()
        .into_any_element()
}

/// A row of the "+" menu: what it adds, and from where.
fn plus_row(
    id: &'static str,
    icon: Codicon,
    name: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .min_h(theme::room(theme::PLUS_ROW_HEIGHT, theme::TEXT_BASE))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .whitespace_nowrap()
        .tab_index(0)
        .role(Role::MenuItem)
        .child(codicon(icon, theme::ICON_SIZE, theme::MUTED))
        .child(
            div()
                .w(size(theme::PLUS_NAME_WIDTH))
                .flex_shrink_0()
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(name),
        )
}

fn hint(text: String) -> gpui_kit::Div {
    div()
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(text)
}

fn plus_menu(id: &SessionId, refused: Option<String>, cx: &Context<Shell>) -> AnyElement {
    let (attach, folders) = (id.clone(), id.clone());
    let enabled = refused.is_none();
    let about = refused.unwrap_or_else(|| "For the agent to work in too".into());
    deferred(
        composer::popup("plus-menu", theme::PLUS_MENU_WIDTH)
            .left(size(theme::SPACE_8))
            .role(Role::Menu)
            .aria_label("Add to the message")
            .child(
                plus_row("plus-attach", Codicon::File, "Attach file")
                    .cursor_pointer()
                    .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                    .aria_label("Attach file")
                    .child(hint("From your computer".into()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.close_composer_menu(&attach, cx);
                        this.pick_attachments(&attach, window, cx)
                    }))
                    .test_support(),
            )
            .child(
                plus_row("plus-folder", Codicon::Folder, "Add folder\u{2026}")
                    .aria_label(format!("Add folder\u{2026} {about}"))
                    .child(hint(about))
                    .when(!enabled, |r| r.opacity(theme::DISABLED_OPACITY))
                    .when(enabled, |r| {
                        r.cursor_pointer()
                            .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.toggle_composer_menu(&folders, ComposerMenu::Folders, cx)
                            }))
                    })
                    .test_support(),
            )
            .test_support(),
    )
    .into_any_element()
}

/// "THE SESSION WORKS IN": its own folder and the added ones.
fn list(agents: &AgentSessions, session: &SessionView, cx: &Context<Shell>) -> AnyElement {
    let info = &session.info;
    let added = session.folders_next();
    let mono = Fonts::mono(cx);
    let row = |id: ElementId, folder: &str, place: String| {
        div()
            .id(id)
            .min_h(theme::room(theme::MENU_ITEM_HEIGHT, theme::TEXT_BASE))
            .px(size(theme::SPACE_12))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_8))
            .whitespace_nowrap()
            .aria_label(format!("{folder} {place}"))
            .child(codicon(Codicon::Folder, theme::ICON_SIZE, theme::MUTED))
            .child(
                div()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(folder.to_owned()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(place),
            )
    };
    let worktree = info.workdir.branch().is_some();
    let place = match info.workdir.branch() {
        Some(branch) => branch.to_owned(),
        None => short_path(info.workdir.dir()),
    };
    let own = row(
        "session-folder-own".into(),
        &coris_agent::folders::name(&info.folder),
        place,
    )
    .when(worktree, |r| r.child(hint("worktree".into())))
    .test_support();
    let rows = added.iter().enumerate().map(|(i, folder)| {
        let name = coris_agent::folders::name(folder);
        let (id, remove) = (info.id.clone(), folder.clone());
        row(
            ElementId::Name(format!("session-folder-{i}").into()),
            &name,
            short_path(folder),
        )
        .child(
            div()
                .id(ElementId::Name(format!("session-folder-remove-{i}").into()))
                .size(size(theme::ICON_BUTTON_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(size(theme::RADIUS_ICON_BUTTON))
                .cursor_pointer()
                .tab_index(0)
                .role(Role::Button)
                .hover(|b| b.bg(color(theme::BORDER_STRONG)))
                .aria_label(format!("Remove {name} from Session"))
                .tooltip(|window, cx| Tooltip::new("Remove from Session").build(window, cx))
                .child(codicon(
                    Codicon::Close,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.remove_session_folder(&id, &remove, cx)
                }))
                .test_support(),
        )
        .test_support()
    });
    let add = info.id.clone();
    let shared = added.iter().any(|f| agents.works_there(f, Some(&info.id)));
    let refused = agents
        .works_in_one_folder(&info.agent_id)
        .then(|| one_folder_only(&info.agent_name));
    let note = |id: &'static str, text: String, token| {
        div()
            .id(id)
            .mt(size(theme::SPACE_4))
            .px(size(theme::SPACE_12))
            .pt(size(theme::SPACE_6))
            .pb(size(theme::SPACE_2))
            .border_t_1()
            .border_color(color(theme::BORDER_STRONG))
            .text_size(theme::text(theme::TEXT_SM))
            .text_color(color(token))
            .aria_label(text.clone())
            .child(text)
            .test_support()
    };
    deferred(
        composer::popup("folders-menu", theme::FOLDERS_MENU_WIDTH)
            .left(size(theme::SPACE_8))
            .role(Role::Menu)
            .aria_label("The session works in")
            .child(composer::menu_heading("THE SESSION WORKS IN"))
            .child(own)
            .children(rows)
            .child(
                div()
                    .h(gpui_kit::px(1.))
                    .my(size(theme::SPACE_4))
                    .bg(color(theme::BORDER_STRONG)),
            )
            .child(
                div()
                    .id("session-folder-add")
                    .min_h(theme::room(theme::MENU_ITEM_HEIGHT, theme::TEXT_BASE))
                    .px(size(theme::SPACE_12))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .tab_index(0)
                    .role(Role::MenuItem)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .aria_label("Add Folder\u{2026}")
                    .child("Add Folder\u{2026}")
                    .when_some(refused.clone(), |r, why| {
                        r.opacity(theme::DISABLED_OPACITY).child(hint(why))
                    })
                    .when(refused.is_none(), |r| {
                        r.cursor_pointer()
                            .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.pick_session_folder(&add, window, cx)
                            }))
                    })
                    .test_support(),
            )
            .when(shared, |menu| {
                menu.child(note(
                    "folders-shared",
                    "Another session already works in this folder\u{2019}s working copy.".into(),
                    theme::WARNING,
                ))
            })
            .when(!added.is_empty(), |menu| {
                menu.child(note(
                    "folders-footer",
                    footer(worktree, added),
                    theme::MUTED,
                ))
            })
            .test_support(),
    )
    .into_any_element()
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod tests;
