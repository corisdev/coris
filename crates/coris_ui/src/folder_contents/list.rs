//! What a folder brings, as the questions about it list it
//! (`FolderContents.dc.html`, cards 1 to 6 and 11).

use std::ops::Range;
use std::rc::Rc;

use coris_project::brings::{Changes, Contents, Entry, Kind};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, FocusHandle, FontWeight, HighlightStyle, InteractiveElement as _,
    IntoElement as _, KeyDownEvent, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _, Window, div,
};

use crate::chat::eid;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// So many entries of a kind stand in a question; the page has them all.
const SHOWN: usize = 3;
/// How many characters of the code font fit in a row of a question about
/// trust, and of the wider one about what changed.
pub(crate) const ROOM: usize = 42;
pub(crate) const ROOM_WIDE: usize = 50;
/// The kinds that run, in the order they are listed.
pub(crate) const KINDS: [Kind; 5] = [
    Kind::Unread,
    Kind::Hook,
    Kind::Server,
    Kind::Program,
    Kind::Allows,
];

/// How an entry differs from what the user allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum State {
    Same,
    New,
    /// With the text from before, when Coris still knows it.
    Changed(Option<String>),
    Gone,
}

impl State {
    pub fn word(&self) -> Option<(&'static str, u32)> {
        match self {
            Self::Same => None,
            Self::New => Some(("New", theme::SUCCESS)),
            Self::Changed(_) => Some(("Changed", theme::WARNING)),
            Self::Gone => Some(("Gone", theme::MUTED)),
        }
    }

    /// The line under a changed entry.
    pub fn before(&self) -> Option<String> {
        match self {
            Self::Changed(Some(old)) => Some(format!("before {old}")),
            Self::Changed(None) => Some("Changed since you allowed it".into()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub entry: Entry,
    pub state: State,
}

/// What a question lists of one folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct List {
    pub lines: Vec<Line>,
    /// "4 skills and 2 instruction files"; not after a change.
    pub reads: Option<String>,
}

fn plural(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// "2 hooks", also as the heading of its group.
pub(crate) fn heading<'a>(kind: Kind, entries: impl Iterator<Item = &'a Entry>) -> String {
    let entries: Vec<&Entry> = entries.collect();
    let count = entries.len();
    match kind {
        Kind::Hook => plural(count, "hook", "hooks"),
        Kind::Server => plural(count, "MCP server", "MCP servers"),
        Kind::Program => plural(count, "program or setting", "programs and settings"),
        Kind::Allows if entries.iter().all(|e| is_command(e)) => plural(
            count,
            "command allowed without asking",
            "commands allowed without asking",
        ),
        Kind::Allows => plural(
            count,
            "rule that lets agents do more",
            "rules that let agents do more",
        ),
        Kind::Unread => plural(count, "file Coris cannot read", "files Coris cannot read"),
        Kind::Skill => plural(count, "skill", "skills"),
        Kind::Instructions => plural(count, "instruction file", "instruction files"),
    }
}

/// A rule for a command, as Claude Code or Coris writes it.
fn is_command(entry: &Entry) -> bool {
    entry.name == "permissions.rules" || is_rule(entry) && entry.text.starts_with("Bash(")
}

/// Its text says it all.
fn is_rule(entry: &Entry) -> bool {
    entry.name == "permissions.allow" || entry.name == "permissions.rules"
}

/// "2 hooks, 1 server", for a line of its own.
pub(crate) fn counts<'a>(entries: impl Iterator<Item = &'a Entry>) -> String {
    let entries: Vec<&Entry> = entries.collect();
    let of = |kind: Kind| {
        let group: Vec<&Entry> = entries.iter().copied().filter(|e| e.kind == kind).collect();
        let text = heading(kind, group.iter().copied()).replace("MCP ", "");
        (!group.is_empty()).then_some(text)
    };
    // What cannot be read stands last here: it is the least that is known.
    let kinds = KINDS[1..].iter().chain(&KINDS[..1]);
    kinds.filter_map(|k| of(*k)).collect::<Vec<_>>().join(", ")
}

/// "4 skills and 2 instruction files".
fn reads(contents: &Contents) -> Option<String> {
    let count = |kind: Kind| contents.entries.iter().filter(|e| e.kind == kind).count();
    let kinds = [Kind::Skill, Kind::Instructions].into_iter();
    let found = kinds.filter(|k| count(*k) > 0);
    let found: Vec<String> = found
        .map(|k| heading(k, contents.entries.iter().filter(|e| e.kind == k)))
        .collect();
    (!found.is_empty()).then(|| found.join(" and "))
}

impl List {
    pub fn all(contents: &Contents) -> Self {
        let line = |entry: &Entry| Line {
            entry: entry.clone(),
            state: State::Same,
        };
        Self {
            lines: contents.runs().map(line).collect(),
            reads: reads(contents),
        }
    }

    pub fn changes(changes: Changes) -> Self {
        let line = |entry, state| Line { entry, state };
        let new = changes.new.into_iter().map(|e| line(e, State::New));
        let changed = changes.changed.into_iter();
        let changed = changed.map(|(e, old)| line(e, State::Changed(old)));
        let gone = changes.gone.into_iter().map(|e| line(e, State::Gone));
        Self {
            lines: new.chain(changed).chain(gone).collect(),
            reads: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.reads.is_none()
    }

    fn group(&self, kind: Kind) -> Vec<&Line> {
        self.lines.iter().filter(|l| l.entry.kind == kind).collect()
    }

    /// The entries that have a row, in the order they are shown.
    pub fn shown(&self) -> Vec<&Line> {
        let kinds = KINDS.iter();
        kinds
            .flat_map(|k| self.group(*k).into_iter().take(SHOWN))
            .collect()
    }
}

pub(crate) fn icon(kind: Kind) -> Codicon {
    match kind {
        Kind::Hook => Codicon::Zap,
        Kind::Server => Codicon::Plug,
        Kind::Program => Codicon::Terminal,
        Kind::Allows => Codicon::Unlock,
        Kind::Unread => Codicon::Warning,
        Kind::Skill | Kind::Instructions => Codicon::Book,
    }
}

/// "New hook, SessionStart, node start.js, .claude/settings.json line 4".
pub(crate) fn spoken(line: &Line) -> String {
    let kind = match line.entry.kind {
        Kind::Hook => "hook",
        Kind::Server => "MCP server",
        Kind::Program => "program or setting",
        Kind::Allows => "allowed without asking",
        Kind::Unread => "cannot be read",
        Kind::Skill => "skill",
        Kind::Instructions => "instructions",
    };
    let kind = match line.state.word() {
        Some((word, _)) => format!("{word} {kind}"),
        None => format!("{}{}", kind[..1].to_uppercase(), &kind[1..]),
    };
    let Entry {
        name, text, place, ..
    } = &line.entry;
    let mut spoken = format!("{kind}, {name}");
    if !text.is_empty() {
        spoken.push_str(&format!(", {text}"));
    }
    if line.entry.kind != Kind::Unread {
        spoken.push_str(&format!(", {place} line {}", line.entry.line));
    }
    if let Some(before) = line.state.before() {
        spoken.push_str(&format!(". {before}"));
    }
    if let Some(hidden) = hidden_line(text) {
        spoken.push_str(&format!(". {hidden}"));
    }
    spoken
}

/// "⟨U+200B⟩" stands for what cannot be seen (`brings::show`).
fn marks(text: &str) -> Vec<Range<usize>> {
    let starts = text.match_indices('\u{27e8}').map(|(at, _)| at);
    let mark = |at: usize| {
        let end = text[at..].find('\u{27e9}')?;
        Some(at..at + end + '\u{27e9}'.len_utf8())
    };
    starts.filter_map(mark).collect()
}

/// "2 characters that cannot be seen".
pub(crate) fn hidden_line(text: &str) -> Option<String> {
    let marks = marks(text).into_iter();
    let count = marks.filter(|m| text[m.clone()].contains("U+")).count();
    let many = "characters that cannot be seen";
    (count > 0).then(|| plural(count, "character that cannot be seen", many))
}

/// Text of the folder in the code font, with what hides in it in yellow.
pub(crate) fn code(text: String, cx: &App) -> AnyElement {
    let style = HighlightStyle {
        color: Some(color(theme::WARNING).into()),
        ..HighlightStyle::default()
    };
    let marks: Vec<_> = marks(&text).into_iter().map(|m| (m, style)).collect();
    div()
        .min_w_0()
        .font_family(Fonts::mono(cx))
        .text_size(theme::code(theme::TEXT_SM))
        .child(StyledText::new(text).with_highlights(marks))
        .into_any_element()
}

/// `text` in `room` characters: its start and its end, since what matters
/// may stand at the end of a long command.
pub(crate) fn fitted(text: &str, room: usize) -> String {
    let count = text.chars().count();
    if count <= room {
        return text.to_owned();
    }
    let end = room / 2;
    let start = room.saturating_sub(end + 3);
    let first: String = text.chars().take(start).collect();
    let last: String = text.chars().skip(count - end).collect();
    format!("{first} \u{2026} {last}")
}

/// Opens the file of an entry; the question stays.
pub(crate) type OnOpen = Rc<dyn Fn(&Entry, &mut Window, &mut App)>;

/// "New", "Changed", "Gone".
pub(crate) fn state_chip(state: &State) -> Option<AnyElement> {
    let (word, token) = state.word()?;
    let chip = div()
        .flex_shrink_0()
        .px(size(theme::SPACE_6))
        .rounded(size(theme::RADIUS_CHIP))
        .border_1()
        .border_color(color(token))
        .text_size(theme::text(theme::TEXT_XS))
        .text_color(color(token))
        .child(word);
    Some(chip.into_any_element())
}

fn under(text: String, token: u32) -> AnyElement {
    div()
        .ml(size(theme::SPACE_16))
        .px(size(theme::SPACE_6))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(token))
        .truncate()
        .child(text)
        .into_any_element()
}

/// One entry: Enter and a click open its file, ↑ and ↓ go to the next.
fn row(
    line: &Line,
    ix: usize,
    room: usize,
    focus: &[FocusHandle],
    open: &OnOpen,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let entry = &line.entry;
    let unread = entry.kind == Kind::Unread;
    let named = !is_rule(entry);
    let name = named.then(|| fitted(&entry.name, room / 2));
    let taken = name.as_ref().map_or(0, |n| n.chars().count() + 1);
    let taken = taken + line.state.word().map_or(0, |(w, _)| w.len() + 2);
    let text = match unread {
        // A sentence of Coris, which wraps.
        true => entry.text.clone(),
        false => fitted(&entry.text, room.saturating_sub(taken)),
    };
    let place = SharedString::from(format!("{}:{}", entry.place, entry.line));
    let whole = SharedString::from(match entry.name.is_empty() {
        true => format!("{}\n{place}", entry.text),
        false => format!("{} \u{b7} {}\n{place}", entry.name, entry.text),
    });
    let gone = line.state == State::Gone;
    let group = SharedString::from(format!("brings-{ix}"));
    let (clicked, keyed) = ((open.clone(), entry.clone()), focus.to_vec());
    let focused = focus.get(ix).is_some_and(|f| f.is_focused(window));
    let row = div()
        .id(eid("brings", ix))
        .role(Role::Link)
        .aria_label(spoken(line))
        .when_some(focus.get(ix), |row, focus| row.track_focus(focus))
        .group(group.clone())
        .relative()
        .ml(size(theme::SPACE_16))
        .px(size(theme::SPACE_6))
        .py(gpui_kit::px(1.))
        .rounded(size(theme::RADIUS_CHIP))
        .flex()
        .items_center()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .cursor_pointer()
        .hover(|row| row.bg(color(theme::SELECTED)))
        .when(focused, |row| row.bg(color(theme::SELECTED)))
        .when(unread, |row| row.ml_0().px_0().items_start())
        .when(unread, |row| {
            row.child(codicon(
                Codicon::Warning,
                theme::ICON_SIZE_SMALL,
                theme::WARNING,
            ))
        })
        .children(name.filter(|_| !unread).map(|name| {
            div()
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(name)
        }))
        .child(match unread {
            true => div()
                .min_w_0()
                .text_color(color(theme::WARNING))
                .child(format!("{}. {text}.", entry.name))
                .into_any_element(),
            false => div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(match gone {
                    true => theme::MUTED,
                    false => theme::FOREGROUND_BRIGHT,
                }))
                .when(gone, |text| text.line_through())
                .child(code(text, cx))
                .into_any_element(),
        })
        .children(state_chip(&line.state))
        .child(
            // Over the end of the text, while the entry is pointed at.
            div()
                .absolute()
                .right_0()
                .px(size(theme::SPACE_6))
                .flex()
                .items_center()
                .gap(size(theme::SPACE_4))
                .rounded(size(theme::RADIUS_CHIP))
                .bg(color(theme::SELECTED))
                .text_color(color(theme::MUTED))
                .when(!focused, |place| {
                    place.invisible().group_hover(group, |s| s.visible())
                })
                .child(place)
                .child(codicon(
                    Codicon::LinkExternal,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                )),
        )
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
        .on_click(move |_: &ClickEvent, window, cx| (clicked.0)(&clicked.1, window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            let to = match event.keystroke.key.as_str() {
                "up" => ix.checked_sub(1),
                "down" => Some(ix + 1),
                _ => return,
            };
            cx.stop_propagation();
            if let Some(focus) = to.and_then(|to| keyed.get(to)) {
                focus.focus(window, cx);
            }
        })
        .test_support();
    let before = line.state.before();
    let before = before.map(|b| under(fitted(&b, room + 8), theme::MUTED));
    let hidden = hidden_line(&entry.text).map(|h| under(h, theme::WARNING));
    div()
        .flex()
        .flex_col()
        .child(row)
        .children(before)
        .children(hidden)
        .into_any_element()
}

/// The box around a list.
pub(crate) fn list_box(folder: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("brings-list")
        .role(Role::Group)
        .aria_label(format!("What {folder} brings for agents"))
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_5))
        .pt(size(theme::SPACE_10))
        .pb(size(theme::SPACE_10))
        .pl(size(theme::SPACE_10))
        .pr(size(theme::SPACE_8))
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(theme::SUNKEN))
}

/// A line of Coris's own in the list.
pub(crate) fn note(id: &'static str, icon: Codicon, text: String) -> AnyElement {
    div()
        .id(id)
        .aria_label(text.clone())
        .flex()
        .items_start()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::MUTED))
        .child(codicon(icon, theme::ICON_SIZE_SMALL, theme::MUTED))
        .child(div().min_w_0().child(text))
        .test_support()
        .into_any_element()
}

/// The list of one folder. `focus` has a handle for each of
/// [`List::shown`].
pub(crate) fn render(
    folder: &str,
    list: &List,
    room: usize,
    focus: &[FocusHandle],
    open: &OnOpen,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let mut body = list_box(folder);
    let mut ix = 0;
    for kind in KINDS {
        let group = list.group(kind);
        if group.is_empty() {
            continue;
        }
        if kind != Kind::Unread {
            let text = heading(kind, group.iter().map(|l| &l.entry));
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_8))
                    .child(codicon(icon(kind), theme::ICON_SIZE_SMALL, theme::MUTED))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(text),
                    ),
            );
        }
        for line in group.iter().take(SHOWN) {
            body = body.child(row(line, ix, room, focus, open, window, cx));
            ix += 1;
        }
        if group.len() > SHOWN {
            let more = format!("and {} more", group.len() - SHOWN);
            body = body.child(under(more, theme::MUTED));
        }
    }
    if list.is_empty() {
        let text = "Coris found no hooks, servers or rules for agents in this folder.";
        body = body.child(note("brings-none", Codicon::Info, text.into()));
    } else if let Some(reads) = &list.reads {
        let text = match list.lines.is_empty() {
            true => format!("Coris found nothing that runs. It gives agents {reads}"),
            false => format!("Also gives agents {reads}"),
        };
        body = body.child(note("brings-reads", Codicon::Book, text));
    }
    body.test_support().into_any_element()
}
