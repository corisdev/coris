//! The questions about what a folder brings (`091` US1, US2): the list under
//! every question about trust, and the one after a change.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use coris_agent::SessionId;
use coris_project::brings::{self, Answers, Contents};
use coris_workspace::command::FileTarget;
use gpui_kit::component::dialog::Dialog;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FocusHandle, HighlightStyle, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    StyledText, TestSupportExt as _, WeakEntity, Window, div,
};

use super::answers_to;
use super::list::{self, List, OnOpen};
use crate::Shell;
use crate::agent_sessions::review::{Brought, Place};
use crate::chat::{eid, link};
use crate::dialog::{self, Frame, Level, TrustWords};
use crate::icons::{Codicon, codicon};
use crate::tasking::WhenTrusted;
use crate::tasks_panel::folder_name;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// What a question is about, and what follows its yes.
#[derive(Clone)]
pub(crate) enum Asks {
    /// Whether the folders are trusted. `git`: the git panel asked, which
    /// goes on by itself.
    Trust {
        words: TrustWords,
        git: bool,
        then: WhenTrusted,
    },
    /// What a trusted folder brings that the user has not allowed. With the
    /// session that waits for the answer, if one does.
    Review { session: Option<SessionId> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    Cancel,
    /// "Start Without Them".
    Without,
    /// "Trust and continue", "Allow Changes".
    Allow,
}

/// One folder of a question.
pub(crate) struct Side {
    pub place: Place,
    pub name: String,
    pub contents: Contents,
    pub list: List,
    /// The user never saw a list of this folder.
    pub never: bool,
    /// The branch, when `place` is a worktree.
    branch: Option<String>,
}

pub(crate) struct Question {
    pub asks: Asks,
    pub sides: RefCell<Vec<Side>>,
    /// One for each row of the list, or for each folder.
    rows: RefCell<Vec<FocusHandle>>,
    /// Show All, Cancel, Start Without Them and the yes.
    buttons: [FocusHandle; 4],
    /// It left the dialog for the page.
    pub on_page: Cell<bool>,
}

impl Question {
    pub fn places(&self) -> Vec<Place> {
        self.sides
            .borrow()
            .iter()
            .map(|s| s.place.clone())
            .collect()
    }

    /// The buttons after Cancel, with their ids.
    pub fn picks(&self) -> Vec<(&'static str, &'static str, Pick)> {
        let never = self.sides.borrow().iter().any(|s| s.never);
        match &self.asks {
            Asks::Trust { words, .. } => vec![("dialog-confirm", words.confirm, Pick::Allow)],
            Asks::Review { .. } => vec![
                ("dialog-without", "Start Without Them", Pick::Without),
                (
                    "dialog-confirm",
                    if never { "Allow" } else { "Allow Changes" },
                    Pick::Allow,
                ),
            ],
        }
    }
}

/// "web brings something new for agents".
pub(crate) fn review_title(name: &str, never: bool) -> String {
    match never {
        true => format!("{name} brings something that agents run"),
        false => format!("{name} brings something new for agents"),
    }
}

/// Whether the user would answer for something else than they saw.
fn differs(seen: &[Side], now: &[Side]) -> bool {
    let marks = |sides: &[Side]| -> Vec<String> {
        let runs = sides.iter().flat_map(|s| s.contents.runs());
        runs.map(|e| e.mark.clone()).collect()
    };
    marks(seen) != marks(now)
}

impl Shell {
    /// Asks whether `folders` are trusted and lists what they bring. After a
    /// yes they are, what was listed is allowed, and `then` runs.
    pub(crate) fn ask_trust(
        &mut self,
        folders: Vec<PathBuf>,
        words: TrustWords,
        then: WhenTrusted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let git = false;
        self.ask(folders, Asks::Trust { words, git, then }, window, cx);
    }

    /// The same for the git panel, whose operation the reading of its
    /// repositories again would end.
    pub(crate) fn ask_trust_for_git(
        &mut self,
        folder: PathBuf,
        name: &str,
        then: dialog::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let words = dialog::trust_git(name);
        let then: WhenTrusted = Rc::new(move |_, window, cx| {
            // It updates the panel, and through it perhaps the window.
            let then = then.clone();
            window.defer(cx, move |window, cx| then(window, cx));
        });
        let git = true;
        self.ask(vec![folder], Asks::Trust { words, git, then }, window, cx);
    }

    fn ask(
        &mut self,
        folders: Vec<PathBuf>,
        asks: Asks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for folder in &folders {
            // Folders below are looked for meanwhile, if they are not known.
            if !self.contents.below.contains_key(folder) {
                self.look_again(folder.clone(), std::time::Duration::ZERO, cx);
            }
        }
        let place = |folder: PathBuf| Place {
            dir: folder.clone(),
            folder,
        };
        let places = folders.into_iter().map(place).collect();
        self.open_question(asks, places, window, cx);
    }

    /// The question about what a session's folder brings, which it waits
    /// for: the user sent it something, or pressed "Review…".
    pub(crate) fn review_session(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.agents.read(cx).place_to_review(id) else {
            // It was answered elsewhere, or the files are as they were.
            return self.refresh_policies(cx);
        };
        let mut open = self.contents.questions.iter();
        let asked = open.find(|q| q.is_review() && q.places().contains(&place));
        if let Some(asked) = asked {
            if asked.on_page.get() {
                self.open_contents(place, None, cx);
            }
            return;
        }
        let session = Some(id.clone());
        self.open_question(Asks::Review { session }, vec![place], window, cx);
    }

    /// For the pictures.
    #[cfg(feature = "visual-test")]
    pub(crate) fn last_question(&self) -> Option<Rc<Question>> {
        self.contents.questions.last().cloned()
    }

    pub(super) fn below_of(&self, place: &Place) -> Vec<PathBuf> {
        let below = self.contents.below.get(&place.folder);
        let below = below.map(Vec::as_slice).unwrap_or_default();
        crate::agent_sessions::review::below_in(below, place)
    }

    fn read_side(&self, place: &Place, asks: &Asks, cx: &App) -> Side {
        let below = self.below_of(place);
        let contents = brings::read(&place.dir, &place.folder, &below);
        let answers = self.answers_for(&place.folder);
        let never = answers.is_empty();
        let list = match asks {
            Asks::Review { .. } if !never => self.changes_in(place, &contents, &answers),
            _ => List::all(&contents),
        };
        Side {
            name: folder_name(self, &place.folder),
            branch: self.branch_at(place, cx),
            place: place.clone(),
            contents,
            list,
            never,
        }
    }

    pub(super) fn changes_in(&self, place: &Place, contents: &Contents, answers: &Answers) -> List {
        let before = self.contents.allowed.get(&place.folder);
        List::changes(brings::changes(contents, answers, before))
    }

    fn open_question(
        &mut self,
        asks: Asks,
        places: Vec<Place>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sides: Vec<Side> = places
            .iter()
            .map(|p| self.read_side(p, &asks, cx))
            .collect();
        let question = Rc::new(Question {
            asks,
            sides: RefCell::new(sides),
            rows: RefCell::default(),
            buttons: dialog::handles(cx).map(|b| b.tab_stop(true)),
            on_page: Cell::new(false),
        });
        question.make_rows(cx);
        self.contents.questions.push(question.clone());
        let shell = cx.entity().downgrade();
        let cancel = question.buttons[1].clone();
        dialog::open(&cancel, window, cx, move |dialog, window, cx| {
            render(dialog, &question, &shell, window, cx)
        });
    }

    /// The lists of the open questions, after a folder was read again.
    pub(super) fn questions_read_again(&mut self, cx: &mut Context<Self>) {
        for question in self.contents.questions.clone() {
            if question.is_review() {
                // It changes only when the user answers: what is allowed has
                // to be what they read.
                continue;
            }
            let places = question.places();
            let sides = places.iter().map(|p| self.read_side(p, &question.asks, cx));
            let sides: Vec<Side> = sides.collect();
            let grew = |(old, new): (&Side, &Side)| {
                let mut lines = old.list.lines.iter();
                lines.all(|line| new.list.lines.contains(line))
            };
            // The folders below were found. Any other change is a new
            // question, once the user has answered this one.
            if question.sides.borrow().iter().zip(&sides).all(grew) {
                *question.sides.borrow_mut() = sides;
                question.make_rows(cx);
            }
        }
    }

    /// Closes the questions that were answered in another window.
    pub(crate) fn questions_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answered = |q: &Rc<Question>| match &q.asks {
            Asks::Trust { .. } => q.places().iter().all(|p| self.is_trusted_folder(&p.folder)),
            Asks::Review { .. } => q.places().iter().all(|p| {
                let answers = self.answers_for(&p.folder);
                let contents = brings::read(&p.dir, &p.folder, &self.below_of(p));
                let mut runs = contents.runs();
                !self.is_trusted_folder(&p.folder)
                    || !answers.is_empty() && runs.all(|e| answers.contains_key(&e.mark))
            }),
        };
        let (done, open): (Vec<_>, Vec<_>) =
            (self.contents.questions.iter().cloned()).partition(answered);
        self.contents.questions = open;
        for question in done {
            match question.on_page.get() {
                true => self.page_answered(&question, cx),
                false => dialog::close(window, cx),
            }
        }
    }

    /// The user's answer. When the folder changed since they saw the list,
    /// they are asked again.
    pub(crate) fn answer_question(
        &mut self,
        question: &Rc<Question>,
        pick: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.contents.questions.len();
        self.contents.questions.retain(|q| !Rc::ptr_eq(q, question));
        if self.contents.questions.len() == open {
            return;
        }
        self.page_answered(question, cx);
        if pick == Pick::Cancel {
            if let Asks::Review { session: Some(id) } = &question.asks {
                self.take_messages_back(id, window, cx);
            }
            return;
        }
        let places = question.places();
        let now = places.iter().map(|p| self.read_side(p, &question.asks, cx));
        let now: Vec<Side> = now.collect();
        if differs(&question.sides.borrow(), &now) {
            return self.open_question(question.asks.clone(), places, window, cx);
        }
        if let Err(error) = self.save_answers(&now, &question.asks, pick) {
            let text = format!("Could not save the answer: {error}");
            return self.error_toast(text, cx);
        }
        match &question.asks {
            Asks::Trust { git, then, .. } => {
                match git {
                    true => self.refresh_policies(cx),
                    false => self.sync_git(window, cx),
                }
                then(self, window, cx);
            }
            Asks::Review { .. } => self.refresh_policies(cx),
        }
        cx.notify();
    }

    fn save_answers(
        &mut self,
        sides: &[Side],
        asks: &Asks,
        pick: Pick,
    ) -> Result<(), coris_workspace::StateError> {
        for side in sides {
            let Side {
                place, contents, ..
            } = side;
            let folder = &place.folder;
            // Saved in the user's data, never in the folder.
            match (asks, pick) {
                (Asks::Trust { .. }, _) => {
                    let answers = answers_to(contents.runs(), true);
                    self.state.trust_with(folder, &answers)?;
                }
                (_, Pick::Allow) => {
                    let answers = answers_to(contents.runs(), true);
                    self.state.answer_contents(folder, &answers)?;
                }
                _ => {
                    let known = self.answers_for(folder);
                    let open = contents.runs().filter(|e| !known.contains_key(&e.mark));
                    let answers = answers_to(open, false);
                    self.state.answer_contents(folder, &answers)?;
                }
            }
            self.remember(folder, contents);
        }
        Ok(())
    }

    /// Cancel: what the user sent is theirs again, in the message box.
    fn take_messages_back(&mut self, id: &SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let messages = self.agents.update(cx, |a, cx| a.cancel_review(id, cx));
        for message in messages {
            let composer = self.agents.update(cx, |a, _| {
                let session = a.session_mut(id)?;
                session.attachments.extend(message.attachments);
                session.fork_context = message.context;
                session.review_views.edited.extend(message.findings);
                Some(session.composer.clone())
            });
            if let Some(composer) = composer.filter(|_| !message.text.is_empty()) {
                crate::tasking::append(&composer, message.text, window, cx);
            }
        }
    }

    /// The file of an entry, at its line; the focus stays with the question.
    pub(crate) fn open_entry(
        &mut self,
        entry: &brings::Entry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let file = FileTarget {
            path: entry.path.clone(),
            line: Some(entry.line),
            column: None,
        };
        let _ = self.open_file_at(&file, true, window, cx);
    }

    /// The branch of the worktree at `place`.
    pub(super) fn branch_at(&self, place: &Place, cx: &App) -> Option<String> {
        let sessions = self.agents.read(cx).sessions().iter();
        let mut workdirs = sessions.map(|s| &s.info.workdir);
        let workdir = workdirs.find(|w| w.dir() == place.dir)?;
        workdir.branch().map(str::to_owned)
    }

    /// "Show All": the page takes the question over.
    fn show_all(&mut self, question: &Rc<Question>, cx: &mut Context<Self>) {
        let Some(place) = question.places().into_iter().next() else {
            return;
        };
        question.on_page.set(true);
        self.open_contents(place, Some(question.clone()), cx);
    }
}

impl Question {
    /// A focus handle for each row there is.
    fn make_rows(&self, cx: &mut App) {
        let sides = self.sides.borrow();
        let count = match &sides[..] {
            [side] => side.list.shown().len(),
            sides => sides.len(),
        };
        let mut rows = self.rows.borrow_mut();
        rows.truncate(count);
        while rows.len() < count {
            rows.push(cx.focus_handle().tab_stop(true));
        }
    }
}

/// What a button or a row does.
type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// Runs `f` on the window, after the update that is running.
fn act(
    shell: &WeakEntity<Shell>,
    f: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> Act {
    let shell = shell.clone();
    Rc::new(move |window, cx| {
        shell.update(cx, |shell, cx| f(shell, window, cx)).ok();
    })
}

fn render(
    dialog: Dialog,
    question: &Rc<Question>,
    shell: &WeakEntity<Shell>,
    window: &mut Window,
    cx: &mut App,
) -> Dialog {
    let pick = |pick: Pick| {
        let question = question.clone();
        act(shell, move |shell, window, cx| {
            shell.answer_question(&question, pick, window, cx)
        })
    };
    let close_and = |f: Act| -> Act {
        Rc::new(move |window, cx| {
            dialog::close(window, cx);
            f(window, cx);
        })
    };
    let [all_focus, cancel_focus, without_focus, confirm_focus] = question.buttons.clone();
    // What Enter does on each: Cancel, unless something else has the focus.
    let mut enter: Vec<(FocusHandle, Act)> = Vec::new();

    let sides = question.sides.borrow();
    let rows = question.rows.borrow();
    let on_open: OnOpen = {
        let (shell, rows) = (shell.clone(), rows.clone());
        Rc::new(move |entry, window, cx| {
            shell
                .update(cx, |shell, cx| shell.open_entry(entry, window, cx))
                .ok();
            keep_focus(&rows, window, cx);
        })
    };
    let mut body = div().flex().flex_col().gap(size(theme::SPACE_10));
    let title = match &question.asks {
        Asks::Trust { words, .. } => {
            body = body.child(dialog::named_text(
                words.lead,
                &words.names,
                &words.text,
                cx,
            ));
            words.title.clone()
        }
        Asks::Review { .. } => {
            let side = &sides[0];
            body = body
                .children(side.branch.as_ref().map(|b| worktree_line(b, cx)))
                .child("Hooks and servers run with your access as soon as an agent starts.");
            review_title(&side.name, side.never).into()
        }
    };
    let mut footer_left = None;
    match &sides[..] {
        [side] => {
            for (line, focus) in side.list.shown().iter().zip(rows.iter()) {
                let (open, entry) = (on_open.clone(), line.entry.clone());
                let open = move |window: &mut Window, cx: &mut App| open(&entry, window, cx);
                enter.push((focus.clone(), Rc::new(open)));
            }
            let room = match question.asks {
                Asks::Trust { .. } => list::ROOM,
                Asks::Review { .. } => list::ROOM_WIDE,
            };
            body = body.child(list::render(
                &side.name, &side.list, room, &rows, &on_open, window, cx,
            ));
            if !side.list.is_empty() {
                let question = question.clone();
                let show = close_and(act(shell, move |shell, _, cx| {
                    shell.show_all(&question, cx)
                }));
                enter.push((all_focus.clone(), show.clone()));
                let focused = all_focus.is_focused(window);
                let show_all = link("dialog-show-all".into(), "Show All")
                    .role(Role::Button)
                    .track_focus(&all_focus)
                    .px(size(theme::SPACE_4))
                    .rounded(size(theme::RADIUS_CHIP))
                    .when(focused, |all| all.bg(color(theme::SELECTED)))
                    .on_click(move |_: &ClickEvent, window, cx| show(window, cx))
                    .test_support();
                footer_left = Some(show_all.into_any_element());
            }
        }
        sides => {
            for (ix, side) in sides.iter().enumerate() {
                let place = side.place.clone();
                let kept = rows.clone();
                let open = act(shell, move |shell, _, cx| {
                    shell.open_contents(place.clone(), None, cx)
                });
                let open: Act = Rc::new(move |window, cx| {
                    open(window, cx);
                    keep_focus(&kept, window, cx);
                });
                enter.push((rows[ix].clone(), open.clone()));
                body = body.child(block(ix, side, &rows[ix], open, window));
            }
        }
    }

    let mut footer = Vec::new();
    let cancel = pick(Pick::Cancel);
    let cancelled = close_and(cancel.clone());
    let neutral = |id, label: &'static str, on: Act| {
        dialog::button(id, label.into(), theme::ELEVATED)
            .text_color(color(theme::FOREGROUND_BRIGHT))
            .border_color(color(theme::BORDER_STRONG))
            .on_click(move |_: &ClickEvent, window, cx| on(window, cx))
    };
    footer.push((
        cancel_focus,
        neutral("dialog-cancel", "Cancel", cancelled.clone()),
    ));
    for (id, label, picked) in question.picks() {
        let focus = match picked {
            Pick::Without => without_focus.clone(),
            _ => confirm_focus.clone(),
        };
        let on = close_and(pick(picked));
        enter.push((focus.clone(), on.clone()));
        footer.push((focus, neutral(id, label, on)));
    }
    let width = match &question.asks {
        Asks::Trust { .. } => theme::DIALOG_WIDTH,
        Asks::Review { .. } => theme::CONTENTS_DIALOG_WIDTH,
    };
    dialog::frame(
        dialog,
        Frame {
            width,
            level: Level::Warning,
            title,
            body: body.into_any_element(),
            footer_left,
            footer,
        },
        window,
    )
    .on_ok(move |_, window, cx| {
        let focused = enter.iter().find(|(focus, _)| focus.is_focused(window));
        match focused {
            Some((_, on)) => on(window, cx),
            None => cancelled(window, cx),
        }
        false
    })
    .on_cancel(move |_, window, cx| {
        cancel(window, cx);
        true
    })
}

/// Gives the focus back to the row that has it, once the file it opened has
/// taken it.
fn keep_focus(rows: &[FocusHandle], window: &mut Window, cx: &mut App) {
    let row = rows.iter().find(|row| row.is_focused(window));
    if let Some(row) = row.or(rows.first()).cloned() {
        window.defer(cx, move |window, cx| {
            window.defer(cx, move |window, cx| row.focus(window, cx));
        });
    }
}

/// The line over a session's message box: what of a folder waits for the
/// user, or does not run.
pub(crate) fn bar(id: &SessionId, brought: &Brought, cx: &mut Context<Shell>) -> AnyElement {
    let name = coris_agent::folders::name(&brought.place.folder);
    let (icon, tint) = match brought.asks {
        true => (Codicon::Warning, theme::WARNING),
        false => (Codicon::CircleSlash, theme::FOREGROUND),
    };
    let bold = |text: String| {
        let bright = HighlightStyle::color(color(theme::FOREGROUND_BRIGHT).into());
        let at = text.find(&name).unwrap_or_default();
        StyledText::new(text).with_highlights([(at..at + name.len(), bright)])
    };
    let text = match brought.asks {
        true => review_title(&name, brought.never),
        false => format!("Works without what {name} brings: {}", brought.counts),
    };
    let session = id.clone();
    let bar = div()
        .id("brings-bar")
        .role(Role::Status)
        .aria_label(format!("{text}. Review"))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .py(size(theme::SPACE_7))
        .px(size(theme::SPACE_12))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .bg(color(theme::PANEL))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::FOREGROUND))
        .child(codicon(icon, theme::ICON_SIZE_SMALL, tint))
        .child(div().flex_1().min_w_0().child(bold(text)))
        .child(
            link("brings-review".into(), "Review\u{2026}")
                .role(Role::Button)
                .tab_index(0)
                .flex_shrink_0()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.review_session(&session, window, cx)
                }))
                .test_support(),
        )
        .test_support();
    // As wide as the message box.
    div()
        .w_full()
        .max_w(theme::chat_width())
        .px(size(theme::SPACE_24))
        .pb(size(theme::SPACE_8))
        .child(bar)
        .into_any_element()
}

/// "Worktree on agent/cart-test": the files of that branch count.
fn worktree_line(branch: &str, cx: &App) -> AnyElement {
    div()
        .id("brings-worktree")
        .aria_label(format!("Worktree on {branch}"))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(codicon(
            Codicon::GitBranch,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .child("Worktree on")
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_family(Fonts::mono(cx))
                .text_size(theme::code(theme::TEXT_SM))
                .text_color(color(theme::FOREGROUND))
                .child(branch.to_owned()),
        )
        .test_support()
        .into_any_element()
}

/// One of several folders: numbers only; a click opens its page.
fn block(ix: usize, side: &Side, focus: &FocusHandle, open: Act, window: &Window) -> AnyElement {
    let counts = list::counts(side.list.lines.iter().map(|l| &l.entry));
    let counts = match counts.is_empty() {
        true => "Coris found no hooks, servers or rules for agents.".to_owned(),
        false => counts,
    };
    let focused = focus.is_focused(window);
    div()
        .id(eid("brings-folder", ix))
        .role(Role::Link)
        .aria_label(format!("{}: {counts}", side.name))
        .track_focus(focus)
        .flex()
        .items_start()
        .gap(size(theme::SPACE_8))
        .py(size(theme::SPACE_8))
        .px(size(theme::SPACE_10))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(match focused {
            true => theme::SELECTED,
            false => theme::SUNKEN,
        }))
        .cursor_pointer()
        .hover(|block| block.bg(color(theme::SELECTED)))
        .child(codicon(
            Codicon::RootFolder,
            theme::ICON_SIZE_SMALL,
            theme::MUTED,
        ))
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(side.name.clone()),
                )
                .child(
                    div()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(counts),
                ),
        )
        .on_click(move |_: &ClickEvent, window, cx| open(window, cx))
        .test_support()
        .into_any_element()
}
