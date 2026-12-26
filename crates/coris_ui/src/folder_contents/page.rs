//! The page "What <folder> brings" (`091` US3; `FolderContents.dc.html`,
//! cards 9 and 10): everything a folder brings, in a center tab.

use std::path::Path;
use std::rc::Rc;

use coris_project::brings::{self, Agent, Contents, Kind};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement as _, KeyDownEvent, ListAlignment, ListState, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, WeakEntity,
    Window, div, list, px,
};

use super::ask::{Asks, Pick, Question};
use super::list::{self, Line, List, State};
use crate::agent_sessions::review::Place;
use crate::chat::eid;
use crate::git_panel::unique_names;
use crate::icons::{Codicon, codicon};
use crate::tasks_panel::folder_name;
use crate::theme::{self, color, size};
use crate::widgets::Fonts;
use crate::{CenterTab, Shell};
use coris_workspace::palette::Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentsTabId(pub usize);

/// What a tab bar shows of a page.
pub struct ContentsTabInfo {
    pub id: ContentsTabId,
    pub title: String,
}

pub(crate) struct ContentsPage {
    id: ContentsTabId,
    pub(super) place: Place,
    name: String,
    branch: Option<String>,
    contents: Contents,
    standing: Standing,
    rows: Rc<Vec<Row>>,
    list: ListState,
    /// The row the arrows are on.
    selected: Option<usize>,
    pub focus: FocusHandle,
    /// The question that came here with "Show All".
    question: Option<Rc<Question>>,
}

/// Where the user's word about the folder stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Standing {
    /// With the time in milliseconds.
    Allowed(Option<i64>),
    /// Nothing in it runs.
    Nothing,
    NotReviewed,
    /// "2 new, 1 changed since you allowed it on 26 December".
    Changed(String),
    Restricted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Row {
    Title,
    Standing,
    /// A limit was reached.
    NotWhole,
    Heading(Kind, String),
    /// "Only read: 4 skills, 2 instruction files".
    ReadOnly(String),
    /// `last` of its card.
    Entry {
        line: Line,
        last: bool,
    },
    None,
    Limits,
}

/// The palette's command for one folder, before its name and its path.
const COMMAND: &str = "Show What This Folder Brings: ";
const OF_FOLDER: &str = "folder.contents\u{1f}";

const LIMITS: [&str; 3] = [
    "What a listed script or server starts in turn",
    "Skills in folders that git ignores",
    "Agents other than Claude Code and Codex, and sessions in a terminal",
];

/// "26 December", with the year when it is another one.
fn day(at: i64) -> Option<String> {
    let zone = jiff::tz::TimeZone::system();
    let at = jiff::Timestamp::from_millisecond(at).ok()?;
    let at = at.to_zoned_datetime(zone.clone());
    let now = jiff::Timestamp::from_millisecond(coris_agent::now_millis() as i64).ok()?;
    let format = match now.to_zoned_datetime(zone).year() == at.year() {
        true => "%-d %B",
        false => "%-d %B %Y",
    };
    Some(at.strftime(format).to_string())
}

/// `~/code/shop/web`.
fn shown_path(path: &Path) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// The rows of a page: what runs, with what changed marked in `changes`,
/// then what is only read.
fn rows(contents: &Contents, changes: &List) -> Vec<Row> {
    let state = |entry: &brings::Entry| {
        let line = changes.lines.iter().find(|l| l.entry == *entry);
        line.map_or(State::Same, |l| l.state.clone())
    };
    let gone = |l: &&Line| l.state == State::Gone;
    let gone: Vec<&Line> = changes.lines.iter().filter(gone).collect();
    let mut rows = vec![Row::Title, Row::Standing];
    if !contents.whole {
        rows.push(Row::NotWhole);
    }
    let mut card = |heading: Row, lines: Vec<Line>| {
        let count = lines.len();
        if count == 0 {
            return;
        }
        rows.push(heading);
        rows.extend(lines.into_iter().enumerate().map(|(ix, line)| Row::Entry {
            line,
            last: ix + 1 == count,
        }));
    };
    let of = |kind: Kind| contents.entries.iter().filter(move |e| e.kind == kind);
    for kind in list::KINDS {
        let here = of(kind).map(|entry| Line {
            entry: entry.clone(),
            state: state(entry),
        });
        let left = gone.iter().filter(|l| l.entry.kind == kind);
        let lines = here.chain(left.map(|l| (*l).clone())).collect();
        card(Row::Heading(kind, list::heading(kind, of(kind))), lines);
    }
    let read = [Kind::Skill, Kind::Instructions];
    let counts = read.iter().filter(|k| of(**k).next().is_some());
    let counts: Vec<String> = counts.map(|k| list::heading(*k, of(*k))).collect();
    let lines = read.iter().flat_map(|k| of(*k)).map(|entry| Line {
        entry: entry.clone(),
        state: State::Same,
    });
    let heading = Row::ReadOnly(format!("Only read: {}", counts.join(", ")));
    card(heading, lines.collect());
    if contents.entries.is_empty() && gone.is_empty() {
        rows.push(Row::None);
    }
    rows.push(Row::Limits);
    rows
}

impl Shell {
    fn contents_page(&self, id: ContentsTabId) -> Option<&ContentsPage> {
        self.contents.pages.iter().find(|p| p.id == id)
    }

    pub(crate) fn has_contents_page(&self, id: ContentsTabId) -> bool {
        self.contents_page(id).is_some()
    }

    pub(crate) fn contents_tabs(&self) -> Vec<ContentsTabInfo> {
        let info = |p: &ContentsPage| ContentsTabInfo {
            id: p.id,
            title: match &p.branch {
                Some(branch) => format!("What {} brings on {branch}", p.name),
                None => format!("What {} brings", p.name),
            },
        };
        self.contents.pages.iter().map(info).collect()
    }

    /// Opens the page of `place`, with the question the user looks closer at.
    pub(crate) fn open_contents(
        &mut self,
        place: Place,
        question: Option<Rc<Question>>,
        cx: &mut Context<Self>,
    ) {
        let open = self.contents.pages.iter().position(|p| p.place == place);
        let at = open.unwrap_or_else(|| {
            let id = ContentsTabId(self.contents.next_page);
            self.contents.next_page += 1;
            self.contents.pages.push(ContentsPage {
                id,
                name: folder_name(self, &place.folder),
                branch: self.branch_at(&place, cx),
                place,
                contents: Contents::default(),
                standing: Standing::Restricted,
                rows: Rc::default(),
                list: ListState::new(0, ListAlignment::Top, px(600.)),
                selected: None,
                focus: cx.focus_handle().tab_stop(true),
                question: None,
            });
            self.contents.pages.len() - 1
        });
        // One question at a time: the one before it was not answered.
        let page = &mut self.contents.pages[at];
        if question.is_some() {
            page.question = question;
        }
        let id = page.id;
        self.pages_read_again(cx);
        self.watch_contents();
        self.select_center(CenterTab::Contents(id), cx);
    }

    /// The palette's command: with several folders it asks which.
    pub(crate) fn show_folder_contents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut open = self.workspace.projects.iter().filter(|p| p.available);
        let (first, second) = (open.next().map(|p| p.root.clone()), open.next());
        match (first, second) {
            (Some(root), None) => self.open_folder_contents(&root, cx),
            (None, _) => {}
            _ => {
                let query = format!(">{COMMAND}");
                self.open_quick_pick(Mode::Commands, &query, window, cx)
            }
        }
    }

    /// One command for each folder, for the palette.
    pub(crate) fn contents_commands(&self) -> Vec<(String, String)> {
        let open = self.workspace.projects.iter().filter(|p| p.available);
        let open: Vec<_> = open.collect();
        let names = unique_names(open.iter().map(|p| p.name.as_str()));
        let commands = open.iter().zip(names);
        let commands = commands.map(|(p, name)| {
            let id = format!("{OF_FOLDER}{}", p.root.display());
            (id, format!("{COMMAND}{name}"))
        });
        commands.collect()
    }

    /// Runs one of [`Self::contents_commands`]; false when `id` is not one.
    pub(crate) fn run_contents_command(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let folder = id.strip_prefix(OF_FOLDER);
        if let Some(folder) = folder {
            self.open_folder_contents(Path::new(folder), cx);
        }
        folder.is_some()
    }

    /// The page of an open folder.
    pub(crate) fn open_folder_contents(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let place = Place {
            folder: folder.to_path_buf(),
            dir: folder.to_path_buf(),
        };
        self.open_contents(place, None, cx);
    }

    /// A question that is still open there is cancelled.
    pub(crate) fn close_contents(
        &mut self,
        id: ContentsTabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.contents.pages.iter().position(|p| p.id == id) else {
            return;
        };
        let page = self.contents.pages.remove(at);
        if let Some(question) = page.question {
            self.answer_question(&question, Pick::Cancel, window, cx);
        }
        self.watch_contents();
        if self.center == CenterTab::Contents(id) {
            self.center = self.live_tab(self.previous, cx);
        }
        self.groups_follow(cx);
        cx.notify();
    }

    /// The question of a page has its answer.
    pub(super) fn page_answered(&mut self, question: &Rc<Question>, cx: &mut Context<Self>) {
        for page in &mut self.contents.pages {
            page.question.take_if(|q| Rc::ptr_eq(q, question));
        }
        cx.notify();
    }

    /// The pages follow the files and the answers (US3.4).
    pub(crate) fn pages_read_again(&mut self, cx: &mut Context<Self>) {
        for at in 0..self.contents.pages.len() {
            let place = self.contents.pages[at].place.clone();
            let below = self.below_of(&place);
            let contents = brings::read(&place.dir, &place.folder, &below);
            let answers = self.answers_for(&place.folder);
            let changes = self.changes_in(&place, &contents, &answers);
            let standing = self.standing(&place, &contents, &changes, answers.is_empty());
            // What was never reviewed is all new: no marks.
            let marks = match standing {
                Standing::Changed(_) => changes,
                _ => List::default(),
            };
            let page = &mut self.contents.pages[at];
            // A question here is about what the page shows.
            if let Some(question) = &page.question {
                question.saw(&contents);
            }
            let rows = Rc::new(rows(&contents, &marks));
            if page.rows != rows {
                page.list.reset(rows.len());
                page.selected = None;
                page.rows = rows;
            }
            page.contents = contents;
            page.standing = standing;
        }
        cx.notify();
    }

    fn standing(
        &self,
        place: &Place,
        contents: &Contents,
        changes: &List,
        never: bool,
    ) -> Standing {
        if !self.is_trusted_folder(&place.folder) {
            return Standing::Restricted;
        }
        if contents.runs().next().is_none() {
            return Standing::Nothing;
        }
        if never {
            return Standing::NotReviewed;
        }
        let rows = self.state.folder_answers(&place.folder);
        let rows = rows.unwrap_or_default().into_iter();
        let at = rows.filter(|r| r.allowed).map(|r| r.at).max();
        let count = |new: bool| {
            let lines = changes.lines.iter();
            let of = lines.filter(|l| match l.state {
                State::New => new,
                State::Changed(_) => !new,
                _ => false,
            });
            of.count()
        };
        let counts = [(count(true), "new"), (count(false), "changed")];
        let counts = counts.into_iter().filter(|(n, _)| *n > 0);
        let counts: Vec<String> = counts.map(|(n, word)| format!("{n} {word}")).collect();
        if counts.is_empty() {
            return Standing::Allowed(at);
        }
        let when = at.and_then(day).map(|day| format!(" on {day}"));
        let when = when.unwrap_or_default();
        Standing::Changed(format!("{} since you allowed it{when}", counts.join(", ")))
    }

    /// "Allow" on a page without a question: for exactly what it shows.
    fn allow_page(&mut self, id: ContentsTabId, cx: &mut Context<Self>) {
        let Some(page) = self.contents_page(id) else {
            return;
        };
        let (place, seen) = (page.place.clone(), page.contents.clone());
        let below = self.below_of(&place);
        let now = brings::read(&place.dir, &place.folder, &below);
        if now == seen {
            let answers = super::answers_to(now.runs(), true);
            if let Err(e) = self.state.answer_contents(&place.folder, &answers) {
                self.error_toast(format!("Could not save the answer: {e}"), cx);
            }
            self.remember(&place.folder, &now);
            self.refresh_policies(cx);
        }
        self.pages_read_again(cx);
    }

    /// ↑ and ↓ go from entry to entry, Enter opens one.
    fn contents_key(
        &mut self,
        id: ContentsTabId,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.contents.pages.iter_mut().find(|p| p.id == id) else {
            return;
        };
        let is_entry = |ix: &usize| matches!(page.rows[*ix], Row::Entry { .. });
        let to = match event.keystroke.key.as_str() {
            "down" => {
                let from = page.selected.map_or(0, |ix| ix + 1);
                (from..page.rows.len()).find(is_entry)
            }
            "up" => {
                let to = page.selected.unwrap_or(page.rows.len());
                (0..to).rev().find(is_entry)
            }
            "enter" => {
                let row = page.selected.map(|ix| page.rows[ix].clone());
                if let Some(Row::Entry { line, .. }) = row {
                    cx.stop_propagation();
                    self.open_entry(&line.entry, window, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(to) = to {
            page.selected = Some(to);
            page.list.scroll_to_reveal_item(to);
            cx.notify();
        }
    }

    pub(crate) fn contents_body(
        &mut self,
        id: ContentsTabId,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(page) = self.contents_page(id) else {
            return div().into_any_element();
        };
        let drawn = Drawn {
            id,
            shell: cx.entity().downgrade(),
            name: page.name.clone(),
            path: shown_path(&page.place.dir),
            branch: page.branch.clone(),
            standing: page.standing.clone(),
            rows: page.rows.clone(),
            selected: page.selected,
            question: page.question.clone(),
        };
        let state = page.list.clone();
        let label = format!("What {} brings for agents", page.name);
        div()
            .id(eid("contents-page", id.0))
            .role(Role::List)
            .aria_label(label)
            .track_focus(&page.focus)
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                this.contents_key(id, event, window, cx)
            }))
            .relative()
            .flex_1()
            .min_h_0()
            .child(list(state.clone(), move |ix, _, cx| drawn.row(ix, cx)).size_full())
            .vertical_scrollbar(&state)
            .test_support()
            .into_any_element()
    }
}

/// What the rows of a page are drawn from.
struct Drawn {
    id: ContentsTabId,
    shell: WeakEntity<Shell>,
    name: String,
    path: String,
    branch: Option<String>,
    standing: Standing,
    rows: Rc<Vec<Row>>,
    selected: Option<usize>,
    question: Option<Rc<Question>>,
}

impl Drawn {
    fn row(&self, ix: usize, cx: &mut App) -> AnyElement {
        let row = match &self.rows[ix] {
            Row::Title => self.title(cx),
            Row::Standing => self.standing(),
            Row::NotWhole => list::note(
                "contents-not-whole",
                Codicon::Warning,
                "This list is not whole. The folder has more files than Coris reads.".into(),
            ),
            Row::Heading(kind, text) => heading(list::icon(*kind), text),
            Row::ReadOnly(text) => heading(Codicon::Book, text),
            Row::Entry { line, last } => self.entry(ix, line, *last, cx),
            Row::None => list::note(
                "contents-none",
                Codicon::Info,
                "Coris found no hooks, servers or rules for agents in this folder.".into(),
            ),
            Row::Limits => limits(),
        };
        // A card's rows touch; the rest has room around it.
        let entry = matches!(self.rows[ix], Row::Entry { .. });
        div()
            .w_full()
            .px(size(theme::SPACE_18))
            .when(!entry, |row| row.pt(size(theme::SPACE_12)))
            .when(ix == 0, |row| row.pt(size(theme::SPACE_16)))
            .when(ix + 1 == self.rows.len(), |row| {
                row.pb(size(theme::SPACE_16))
            })
            .child(row)
            .into_any_element()
    }

    fn title(&self, cx: &App) -> AnyElement {
        let agents = [Agent::Claude, Agent::Codex, Agent::Coris].map(Agent::name);
        let [claude, codex, coris] = agents;
        let on = self.branch.as_ref().map(|b| format!(" \u{b7} {b}"));
        div()
            .child(
                div()
                    .id("contents-title")
                    .aria_label(format!("What {} brings", self.name))
                    .text_size(theme::text(theme::TEXT_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(format!("What {} brings", self.name))
                    .test_support(),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(
                        div()
                            .font_family(Fonts::mono(cx))
                            .text_size(theme::code(theme::TEXT_SM))
                            .child(format!("{}{}", self.path, on.unwrap_or_default())),
                    )
                    .child(format!("\u{b7} for {claude}, {codex} and {coris}")),
            )
            .into_any_element()
    }

    fn standing(&self) -> AnyElement {
        let (icon, token, title, text) = match &self.standing {
            Standing::Allowed(at) => (
                Codicon::Pass,
                theme::SUCCESS,
                match at.and_then(day) {
                    Some(day) => format!("Allowed on {day}"),
                    None => "Allowed".to_owned(),
                },
                "Agents run what is listed here".to_owned(),
            ),
            Standing::Nothing => (
                Codicon::Pass,
                theme::SUCCESS,
                "Nothing to allow".to_owned(),
                "Agents run nothing from this folder that Coris knows of".to_owned(),
            ),
            Standing::NotReviewed => (
                Codicon::Question,
                theme::PRIMARY,
                "Not reviewed".to_owned(),
                "You have not seen this list since you trusted the folder".to_owned(),
            ),
            Standing::Changed(text) => (
                Codicon::Warning,
                theme::WARNING,
                "Changed".to_owned(),
                text.clone(),
            ),
            Standing::Restricted => (
                Codicon::Shield,
                theme::MUTED,
                "Restricted".to_owned(),
                "Nothing listed here runs".to_owned(),
            ),
        };
        let asks = self.question.is_some()
            || matches!(self.standing, Standing::NotReviewed | Standing::Changed(_));
        div()
            .id("contents-standing")
            .aria_label(format!("{title}. {text}"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(size(theme::SPACE_10))
            .py(size(theme::SPACE_8))
            .px(size(theme::SPACE_12))
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(match asks {
                true => theme::CONTENTS_BAR_BORDER,
                false => theme::BORDER_STRONG,
            }))
            .bg(color(match asks {
                true => theme::CONTENTS_BAR,
                false => theme::PANEL,
            }))
            .child(codicon(icon, theme::ICON_SIZE, token))
            .child(
                div()
                    .min_w_0()
                    .child(
                        div()
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(text),
                    ),
            )
            .child(div().flex_1())
            .children(self.buttons())
            .test_support()
            .into_any_element()
    }

    /// Those of the question that is open here, else the yes alone.
    fn buttons(&self) -> Vec<AnyElement> {
        let button = |id: &'static str, label: &'static str| {
            crate::dialog::button(id, label.into(), theme::ELEVATED)
                .tab_index(0)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .border_color(color(theme::BORDER_STRONG))
        };
        if let Some(question) = &self.question {
            let cancel = ("dialog-cancel", "Cancel", Pick::Cancel);
            let picks = std::iter::once(cancel).chain(question.picks());
            return picks
                .map(|(id, label, pick)| {
                    let (shell, question) = (self.shell.clone(), question.clone());
                    let id = match id {
                        "dialog-cancel" => "contents-cancel",
                        "dialog-without" => "contents-without",
                        _ => "contents-allow",
                    };
                    button(id, label)
                        .on_click(move |_: &ClickEvent, window, cx| {
                            shell
                                .update(cx, |shell, cx| {
                                    shell.answer_question(&question, pick, window, cx)
                                })
                                .ok();
                        })
                        .into_any_element()
                })
                .collect();
        }
        let label = match self.standing {
            Standing::NotReviewed => "Allow",
            Standing::Changed(_) => "Allow Changes",
            _ => return Vec::new(),
        };
        let (shell, id) = (self.shell.clone(), self.id);
        vec![
            button("contents-allow", label)
                .on_click(move |_: &ClickEvent, _, cx| {
                    shell.update(cx, |shell, cx| shell.allow_page(id, cx)).ok();
                })
                .into_any_element(),
        ]
    }

    fn entry(&self, ix: usize, line: &Line, last: bool, cx: &App) -> AnyElement {
        let entry = &line.entry;
        let selected = self.selected == Some(ix);
        let gone = line.state == State::Gone;
        let place = match entry.kind {
            // Its name is its place already, and it has no line of its own.
            Kind::Unread | Kind::Instructions => entry.place.clone(),
            _ => format!("{}:{}", entry.place, entry.line),
        };
        let (name, text) = match entry.kind {
            Kind::Instructions => ("Instructions".to_owned(), entry.name.clone()),
            Kind::Skill => match entry.name.strip_prefix("skill ") {
                Some(skill) => ("Skill".to_owned(), skill.to_owned()),
                None => (entry.name.clone(), entry.text.clone()),
            },
            _ => (entry.name.clone(), entry.text.clone()),
        };
        let (shell, opened) = (self.shell.clone(), entry.clone());
        let small = |text: String| {
            div()
                .flex_shrink_0()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(text)
        };
        let warning = entry.kind == Kind::Unread;
        let under = |text: Option<String>, token: u32| {
            text.map(|text| {
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(token))
                    .child(text)
            })
        };
        div()
            .id(eid("contents-entry", ix))
            .role(Role::Link)
            .aria_label(list::spoken(line))
            .min_h(size(theme::CONTENTS_ROW))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .py(size(theme::SPACE_4))
            .px(size(theme::SPACE_12))
            .border_color(color(theme::BORDER_STRONG))
            .border_l_1()
            .border_r_1()
            .border_t_1()
            .bg(color(theme::PANEL))
            .when(last, |row| {
                row.border_b_1().rounded_b(size(theme::RADIUS_CARD))
            })
            .when(selected, |row| row.bg(color(theme::SELECTED)))
            .hover(|row| row.bg(color(theme::SELECTED)))
            .cursor_pointer()
            .child(
                small(name)
                    .w(size(theme::CONTENTS_NAME))
                    .text_color(color(match (warning, gone) {
                        (true, _) => theme::WARNING,
                        (_, true) => theme::MUTED,
                        _ => theme::FOREGROUND_BRIGHT,
                    }))
                    .overflow_hidden(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(size(theme::SPACE_8))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_color(color(match gone {
                                        true => theme::MUTED,
                                        false => theme::FOREGROUND_BRIGHT,
                                    }))
                                    .when(gone, |text| text.line_through())
                                    .child(list::code(text, cx)),
                            )
                            .children(list::state_chip(&line.state)),
                    )
                    .children(under(line.state.before(), theme::MUTED))
                    .children(under(list::hidden_line(&entry.text), theme::WARNING)),
            )
            .child(small(entry.agent.name().into()).w(size(theme::CONTENTS_AGENT)))
            .child(
                div()
                    .w(size(theme::CONTENTS_PLACE))
                    .flex_shrink_0()
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::PRIMARY))
                    .overflow_hidden()
                    .child(SharedString::from(place)),
            )
            .on_click(move |_: &ClickEvent, window, cx| {
                shell
                    .update(cx, |shell, cx| shell.open_entry(&opened, window, cx))
                    .ok();
            })
            .test_support()
            .into_any_element()
    }
}

/// The first row of a card.
fn heading(icon: Codicon, text: &str) -> AnyElement {
    div()
        .py(size(theme::SPACE_6))
        .px(size(theme::SPACE_12))
        .border_color(color(theme::BORDER_STRONG))
        .border_l_1()
        .border_r_1()
        .border_t_1()
        .rounded_t(size(theme::RADIUS_CARD))
        .bg(color(theme::PANEL))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child(text.to_owned()),
        )
        .into_any_element()
}

fn limits() -> AnyElement {
    div()
        .id("contents-limits")
        .aria_label(format!("What this list cannot know: {}", LIMITS.join("; ")))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color(theme::FOREGROUND))
                .child("What this list cannot know"),
        )
        .children(LIMITS.map(|limit| div().child(format!("\u{2022} {limit}"))))
        .test_support()
        .into_any_element()
}

/// The page's tab in a tab bar.
pub(crate) fn tab(
    info: &ContentsTabInfo,
    base: gpui_kit::Stateful<gpui_kit::Div>,
    cx: &mut Context<Shell>,
) -> AnyElement {
    let id = info.id;
    let tab = CenterTab::Contents(id);
    base.flex_shrink_0()
        .on_mouse_down(
            gpui_kit::MouseButton::Middle,
            cx.listener(move |this, _, window, cx| this.close_contents(id, window, cx)),
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                this.open_tab_menu(tab, event.position, cx)
            }),
        )
        .child(
            div()
                .max_w(size(theme::PLAN_MENU_WIDTH))
                .truncate()
                .child(info.title.clone()),
        )
        .child(
            div()
                .id(eid("close-contents", id.0))
                .role(Role::Button)
                .aria_label("Close")
                .cursor_pointer()
                .text_color(color(theme::MUTED))
                .child("\u{d7}")
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.close_contents(id, window, cx)
                }))
                .test_support(),
        )
        .map(|el| crate::groups_view::draggable_tab(el, tab, &info.title))
        .aria_label(info.title.clone())
        .test_support()
        .into_any_element()
}

impl Question {
    /// The page shows `contents` now: a yes there is about them.
    fn saw(&self, contents: &Contents) {
        if let [side] = &mut self.sides.borrow_mut()[..] {
            side.contents = contents.clone();
        }
    }

    pub(super) fn is_review(&self) -> bool {
        matches!(self.asks, Asks::Review { .. })
    }
}
