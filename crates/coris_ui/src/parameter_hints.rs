//! Parameter hints: what a call takes, above the line while it is typed
//! (`specs/075-lsp-code-edits` US5). The server is asked again after each
//! edit and move; the last request wins, and an empty answer closes it (R15).

use coris_lsp::signature::{Signature, Signatures};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Focusable as _, FontWeight, HighlightStyle,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, Subscription, Task,
    TestSupportExt as _, UnderlineStyle, Window, actions, anchored, deferred, div, point, px,
};

use crate::Shell;
use crate::code_actions::{place_of, server_docs, settle};
use crate::completion_menu::{Key, Place};
use crate::editor::DocId;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::Fonts;

actions!(editor, [ParameterHints]);

#[derive(Default)]
pub(crate) struct Hinting {
    open: Option<Hints>,
    /// Where the server was last asked, while that is of use.
    at: Option<Place>,
    asking: Option<Task<()>>,
    /// It is asked at the end of this turn, once for all that changes in it.
    due: bool,
}

struct Hints {
    doc: DocId,
    /// Where the popover stands: the cursor when it opened.
    from: usize,
    signatures: Signatures,
    /// The one the user went to; until then the server's choice is shown.
    picked: Option<usize>,
    _blur: Subscription,
}

impl Hints {
    fn shown(&self) -> usize {
        self.picked.unwrap_or(self.signatures.active)
    }
}

impl Shell {
    /// The file in front can be asked about its calls.
    pub(crate) fn can_hint(&self, cx: &App) -> bool {
        let Some(path) = self.active_path(cx).filter(|_| self.front(cx).editable) else {
            return false;
        };
        self.lsp.read(cx).registry.offers(&path).signature
    }

    /// Parameter Hints, by its key or from the palette.
    pub(crate) fn parameter_hints(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self
            .active_doc()
            .and_then(|id| self.editors.read(cx).doc(id));
        let Some((id, state)) = doc.map(|d| (d.id, d.state.clone())) else {
            return;
        };
        state.focus_handle(cx).focus(window, cx);
        self.hint(id, window, cx);
    }

    /// Asks about the call at the cursor of `id`, and shows or closes the
    /// popover by the answer.
    fn hint(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        self.hinting.due = false;
        let Some((place, state)) = self.place(id, cx).filter(|_| self.can_hint(cx)) else {
            return self.close_hints(cx);
        };
        if self.active_doc() != Some(id) {
            return self.close_hints(cx);
        }
        let Some(path) = self.active_path(cx) else {
            return;
        };
        let text = state.read(cx).value();
        // The edit that asks has not reached the servers yet.
        self.lsp.update(cx, |lsp, _| lsp.tell(&path, &text));
        let asked = self.lsp.read(cx).registry.signatures(&path, place.cursor);
        let Some(asked) = asked else {
            return self.close_hints(cx);
        };
        self.hinting.at = Some(place);
        self.hinting.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = asked.await.ok().flatten();
            this.update_in(cx, |this, window, cx| {
                let focus = state.focus_handle(cx);
                let Some(signatures) = answer.filter(|_| focus.is_focused(window)) else {
                    return this.close_hints(cx);
                };
                let same = |h: &Hints| {
                    let labels = |s: &Signatures| s.items.iter().map(|s| s.label.clone()).collect();
                    let (old, new): (Vec<_>, Vec<_>) = (labels(&h.signatures), labels(&signatures));
                    h.doc == id && old == new
                };
                let old = this.hinting.open.take().filter(same);
                let from = old.as_ref().map_or(place.cursor, |old| old.from);
                this.hinting.open = Some(Hints {
                    doc: id,
                    from: from.min(place.cursor),
                    signatures,
                    picked: old.and_then(|old| old.picked),
                    _blur: cx.on_blur(&focus, window, |this, _, cx| this.close_hints(cx)),
                });
                cx.notify();
            })
            .ok();
        }));
    }

    fn close_hints(&mut self, cx: &mut Context<Self>) {
        self.hinting.asking = None;
        self.hinting.at = None;
        if self.hinting.open.take().is_some() {
            cx.notify();
        }
    }

    /// The text or the cursor may have changed: while the popover is open, or
    /// about to be, the server is asked again.
    pub(crate) fn follow_hints(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.hinting.at else { return };
        let now = self.place(at.doc, cx).map(|(place, _)| place);
        if now == Some(at) && self.active_doc() == Some(at.doc) {
            return;
        }
        self.hint_later(at.doc, cx);
    }

    /// Asks once the text has taken the edit it is in.
    pub(crate) fn hint_later(&mut self, id: DocId, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.hinting.due, true) {
            return;
        }
        let shell = cx.entity().downgrade();
        let window = self.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    shell.update(cx, |this, cx| this.hint(id, window, cx))
                })
                .ok();
        });
    }

    /// ↑ and ↓ go through several signatures, Escape closes.
    pub(crate) fn hint_key(&mut self, id: DocId, key: Key, cx: &mut Context<Self>) -> bool {
        let Some(hints) = self.hinting.open.as_mut().filter(|h| h.doc == id) else {
            return false;
        };
        let (shown, count) = (hints.shown(), hints.signatures.items.len());
        match key {
            Key::Up if count > 1 => hints.picked = Some((shown + count - 1) % count),
            Key::Down if count > 1 => hints.picked = Some((shown + 1) % count),
            Key::Escape => self.close_hints(cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// The popover above the line, or below without room.
    pub(crate) fn render_hints(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(hints) = &self.hinting.open else {
            return Vec::new();
        };
        let Some((now, state)) = self.place(hints.doc, cx) else {
            return Vec::new();
        };
        let cursor = place_of(&state, now.cursor, cx);
        let settle = settle(&state, now.cursor, cursor.map(|p| p.origin), cx);
        let mut out = vec![settle.into_any_element()];
        let Some(cursor) = cursor else { return out };
        // It does not move along with what is typed.
        let from = place_of(&state, hints.from.min(now.cursor), cx);
        let from = from.filter(|from| from.top() == cursor.top());
        let left = from.unwrap_or(cursor).left();

        let (at, count) = (hints.shown(), hints.signatures.items.len());
        let shown = &hints.signatures.items[at];
        let spoken = spoken(shown, at, count);
        let current = shown.current.map(|ix| (ix, &shown.parameters[ix]));
        let mark = HighlightStyle {
            color: Some(color(theme::FOREGROUND_BRIGHT).into()),
            font_weight: Some(FontWeight::MEDIUM),
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                color: Some(color(theme::PRIMARY).into()),
                wavy: false,
            }),
            ..HighlightStyle::default()
        };
        let marks = current.iter().map(|(_, p)| (p.range.clone(), mark));
        let marks = marks.filter(|(range, _)| !range.is_empty());
        let mono = Fonts::mono(cx);
        let font = self.editors.read(cx).font_size();
        // The parameter's own words, else the function's.
        let docs = current.and_then(|(ix, p)| Some((Some(ix), p.docs.clone()?)));
        let docs = docs.or_else(|| Some((None, shown.docs.clone()?)));
        let docs = docs.filter(|(_, docs)| !docs.trim().is_empty());
        let docs = docs.map(|(of, docs)| {
            let name = of.map(|ix| name_of(shown, ix));
            div()
                .id("parameter-docs")
                .aria_label(docs.clone())
                .max_h(theme::scaled(theme::HINTS_DOCS_HEIGHT, font))
                .overflow_y_scroll()
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_8))
                .border_t_1()
                .border_color(color(theme::BORDER_STRONG))
                .flex()
                .items_start()
                .gap(size(theme::SPACE_8))
                .children(name.map(|name| {
                    div()
                        .flex_shrink_0()
                        .font_family(mono.clone())
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(name)
                }))
                .child(div().flex_1().min_w_0().child(server_docs(
                    SharedString::from(format!("parameter-docs-{at}-{of:?}")),
                    docs,
                    font,
                    cx,
                )))
                .test_support()
        });
        let which = (count > 1).then(|| {
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(size(theme::SPACE_2))
                .text_color(color(theme::MUTED))
                .child(codicon(
                    Codicon::ChevronUp,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
                .child(format!("{} of {count}", at + 1))
                .child(codicon(
                    Codicon::ChevronDown,
                    theme::ICON_SIZE_SMALL,
                    theme::MUTED,
                ))
        });
        let card = div()
            .id("parameter-hints")
            .role(Role::Status)
            .aria_label(spoken)
            .max_w(theme::scaled(theme::HINTS_WIDTH, font))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_CARD))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .text_size(px(font))
            .text_color(color(theme::FOREGROUND))
            .child(
                div()
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_8))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_10))
                    .children(which)
                    .child(
                        div()
                            .min_w_0()
                            .font_family(mono.clone())
                            .child(StyledText::new(shown.label.clone()).with_highlights(marks)),
                    ),
            )
            .children(docs)
            .test_support();
        let above = cursor.top() > theme::scaled(theme::HINTS_ROOM, font);
        let gap = px(theme::SPACE_4);
        let popup = anchored()
            .snap_to_window_with_margin(px(theme::SPACE_8))
            .map(|el| match above {
                true => (el.anchor(Anchor::BottomLeft)).position(point(left, cursor.top() - gap)),
                false => el.position(point(left, cursor.bottom() + gap)),
            })
            .child(card);
        let popup = deferred(div().absolute().child(popup));
        out.push(
            popup
                .with_priority(gpui_kit::base::POPUP_PRIORITY)
                .into_any_element(),
        );
        out
    }
}

/// The parameter as its declaration begins: `amount` of `amount: u32`.
fn name_of(signature: &Signature, ix: usize) -> String {
    let text = &signature.label[signature.parameters[ix].range.clone()];
    let name = text.split([':', '=']).next().unwrap_or(text);
    name.trim().to_owned()
}

/// What a screen reader says of the popover.
fn spoken(signature: &Signature, shown: usize, count: usize) -> String {
    let mut text = signature.label.clone();
    if let Some(ix) = signature.current {
        let (of, name) = (signature.parameters.len(), name_of(signature, ix));
        text.push_str(&format!(", parameter {} of {of}: `{name}`", ix + 1));
    }
    if count > 1 {
        text.push_str(&format!(", signature {} of {count}", shown + 1));
    }
    text
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    use super::*;
    use crate::changing::tests::caps;
    use crate::completion_menu::tests::{list, listed, open_items, snippet};
    use crate::edit_commands::tests::{act, can, open, press, select, shown, type_in};
    use crate::files::tests::Opened;
    use crate::git_panel::tests::{label, present};
    use crate::lsp::tests::wait;

    const HELP: &str = "textDocument/signatureHelp";

    /// `f(a: u32, b: u32)` with the cursor at `current`.
    fn call(current: usize) -> Value {
        json!({ "signatures": [{ "label": "f(a: u32, b: u32)", "documentation": "Adds.",
            "parameters": [{ "label": "a: u32" },
                           { "label": "b: u32", "documentation": "In cents." }],
            "activeParameter": current }] })
    }

    /// `m.txt`, empty, with a server that gives `answers` one after the
    /// other, and then `null`.
    fn open_calls(cx: &mut TestAppContext, answers: Vec<Value>) -> (Opened, Script) {
        let mut caps = caps();
        caps["signatureHelpProvider"] = json!({ "triggerCharacters": ["(", ","] });
        let script = Script {
            capabilities: Some(caps),
            calls: [(HELP.to_owned(), answers)].into(),
            ..Script::default()
        };
        let items = vec![snippet("foo", "foo(${1:a}, ${2:b})")];
        open_items(cx, ("\n", 0), items, false, script)
    }

    fn open_now(cx: &mut TestAppContext, o: &Opened) -> bool {
        present(cx, o.window, "parameter-hints")
    }

    fn said(cx: &mut TestAppContext, o: &Opened) -> String {
        match open_now(cx, o) {
            true => label(cx, o.window, "parameter-hints"),
            false => String::new(),
        }
    }

    /// Types `text`, and waits until a screen reader hears `what` at the end.
    fn hear(cx: &mut TestAppContext, o: &Opened, text: &str, what: &str) {
        type_in(cx, o, text);
        wait(cx, what, |cx| said(cx, o).ends_with(what));
    }

    /// US5.1, US5.3.
    #[gpui_kit::test]
    fn the_parameter_is_marked_until_the_call_ends(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, vec![call(0), call(1), Value::Null]);
        type_in(cx, &o, "-");
        assert!(script.recorder.with(HELP).is_empty());
        hear(cx, &o, "(", "f(a: u32, b: u32), parameter 1 of 2: `a`");
        assert_eq!(label(cx, o.window, "parameter-docs"), "Adds.");
        hear(cx, &o, ",", "parameter 2 of 2: `b`");
        assert_eq!(label(cx, o.window, "parameter-docs"), "In cents.");
        type_in(cx, &o, ")");
        wait(cx, "the end", |cx| !open_now(cx, &o));
        // Closed: moves ask nobody.
        let asked = script.recorder.with(HELP).len();
        press(cx, &o, "left");
        assert_eq!(script.recorder.with(HELP).len(), asked);
    }

    #[gpui_kit::test]
    fn the_key_asks_and_leaving_closes(cx: &mut TestAppContext) {
        let (o, script) = open_calls(cx, vec![call(0), Value::Null, call(0), call(0)]);
        assert!(can(cx, &o, &ParameterHints));
        let key = match cfg!(target_os = "macos") {
            true => "cmd-shift-space",
            false => "ctrl-shift-space",
        };
        press(cx, &o, key);
        wait(cx, "the hints", |cx| open_now(cx, &o));
        select(cx, &o, &[(1..1, false)]);
        wait(cx, "the end", |cx| !open_now(cx, &o));
        assert_eq!(script.recorder.with(HELP).len(), 2);
        press(cx, &o, key);
        wait(cx, "the hints", |cx| open_now(cx, &o));
        press(cx, &o, "escape");
        assert!(!open_now(cx, &o));
        press(cx, &o, key);
        wait(cx, "the hints", |cx| open_now(cx, &o));
        open(cx, &o, "n.txt");
        assert!(!open_now(cx, &o));
    }

    /// US5.2: ↑ and ↓ belong to the list while it is open.
    #[gpui_kit::test]
    fn several_signatures_are_gone_through(cx: &mut TestAppContext) {
        let several = json!({ "signatures": [{ "label": "g()" }, { "label": "g(x)" },
                                             { "label": "g(x, y)" }], "activeSignature": 1 });
        let (o, _) = open_calls(cx, vec![several; 9]);
        hear(cx, &o, "(", "g(x), signature 2 of 3");
        press(cx, &o, "down");
        assert_eq!(said(cx, &o), "g(x, y), signature 3 of 3");
        press(cx, &o, "down");
        press(cx, &o, "up");
        assert_eq!(said(cx, &o), "g(x, y), signature 3 of 3");
        list(cx, &o, "f");
        press(cx, &o, "up");
        assert_eq!(said(cx, &o), "g(x, y), signature 3 of 3", "stays");
        press(cx, &o, "escape");
        assert!(listed(cx, &o).is_none());
        press(cx, &o, "up");
        assert_eq!(said(cx, &o), "g(x), signature 2 of 3");
    }

    /// Escape closes the list, then the hints, then the places.
    #[gpui_kit::test]
    fn escape_closes_one_at_a_time(cx: &mut TestAppContext) {
        let (o, _) = open_calls(cx, vec![call(0); 20]);
        list(cx, &o, "f");
        press(cx, &o, "tab");
        assert_eq!(shown(cx, &o).0, "foo(a, b)\n");
        hear(cx, &o, "x(", "`a`");
        list(cx, &o, "f");
        press(cx, &o, "escape");
        assert!(listed(cx, &o).is_none() && open_now(cx, &o));
        press(cx, &o, "escape");
        assert!(!open_now(cx, &o));
        // Tab still goes to the next place.
        press(cx, &o, "tab");
        let text = shown(cx, &o).0;
        let last = text.rfind('b').unwrap();
        let id = act(cx, &o, |s, _, _| s.active_doc().unwrap());
        let now = act(cx, &o, |s, _, cx| s.place(id, cx).unwrap().0.cursor);
        assert_eq!(now, last + 1);
    }
}
