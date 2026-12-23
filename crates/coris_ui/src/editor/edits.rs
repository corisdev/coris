//! The commands that change a file's text (`specs/068-editor-commands`): each
//! is one undo step, and Undo and Redo bring its selections back.

use std::ops::Range;

use coris_project::doc::SavedMark;
use coris_project::edit::{self, Edit, Sel};
use coris_project::replace::moved;
use gpui_kit::component::input::EditorState;
use gpui_kit::{App, Context, Window, point};

use super::{DocId, Editors};
use crate::syntax::strings_and_comments;

/// The most steps kept for a file: as many as the component undoes.
const MAX_STEPS: usize = 1_000;

/// A command applied to a file (research R2): what tells its Undo and its
/// Redo from other changes, and the selections they bring back.
pub(super) struct EditStep {
    before: SavedMark,
    after: SavedMark,
    /// What the component selects after Undo.
    span: Range<usize>,
    /// Where it leaves the cursor after Redo.
    caret: usize,
    selections_before: Vec<Sel>,
    selections_after: Vec<Sel>,
}

/// The text from the first of `edits` to the last, once they are made.
fn joined(text: &str, edits: &[(Range<usize>, String)]) -> String {
    let mut new = String::new();
    let mut at = edits.first().map_or(0, |(range, _)| range.start);
    for (range, part) in edits {
        new.push_str(&text[at..range.start]);
        new.push_str(part);
        at = range.end;
    }
    new
}

/// The search of Add Next Occurrence, while the selections are those it set
/// last (research R6).
pub(super) struct Occurrences {
    needle: String,
    /// It began from a cursor in a word.
    whole_word: bool,
    selections: Vec<Sel>,
}

/// The selections before each Expand Selection, while they are those it set
/// last (research R6).
pub(super) struct Expansion {
    steps: Vec<Vec<Sel>>,
    selections: Vec<Sel>,
}

pub(super) fn selections(state: &EditorState) -> Vec<Sel> {
    let all = state.selections().into_iter();
    all.map(|(range, reversed)| Sel::new(range, reversed))
        .collect()
}

pub(super) fn select(state: &mut EditorState, sels: &[Sel], cx: &mut Context<EditorState>) {
    let all = sels.iter().map(|s| (s.range.clone(), s.reversed));
    state.set_selections(all.collect(), cx);
}

/// `edit` with at least one character replaced: Undo then selects it, which
/// a cursor left by deleting the inserted text by hand does not.
fn widened(text: &str, mut edit: Edit) -> Edit {
    if edit.span.is_empty() {
        if let Some(next) = text[edit.span.end..].chars().next() {
            edit.span.end += next.len_utf8();
            edit.text.push(next);
        } else if let Some(last) = text.chars().next_back() {
            edit.span.start -= last.len_utf8();
            edit.text.insert(0, last);
        }
    }
    edit
}

impl Editors {
    /// The selections of a file, the active one first.
    pub fn selections(&self, id: DocId, cx: &App) -> Vec<Sel> {
        self.doc(id)
            .map(|d| selections(d.state.read(cx)))
            .unwrap_or_default()
    }

    /// Runs `command` on the text and the selections of `id`, as one undo
    /// step. Does nothing in a read-only file and while an input method is
    /// composing.
    pub fn apply_edit(
        &mut self,
        id: DocId,
        command: impl FnOnce(&str, &[Sel]) -> Option<Edit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.doc_mut(id).filter(|d| !d.read_only) else {
            return;
        };
        let state = doc.state.clone();
        if state.read(cx).is_composing() {
            return;
        }
        let text = state.read(cx).value();
        let selections_before = selections(state.read(cx));
        let Some(edit) = command(&text, &selections_before) else {
            return;
        };
        let Edit {
            span,
            text: new,
            selections: selections_after,
        } = widened(&text, edit);
        let caret = span.start + new.len();
        state.update(cx, |state, cx| {
            state.set_selected_range(span.clone(), cx);
            state.replace(new, window, cx);
            select(state, &selections_after, cx);
        });
        let step = EditStep {
            before: SavedMark::new(&text),
            after: SavedMark::new(&state.read(cx).value()),
            span,
            caret,
            selections_before,
            selections_after,
        };
        if doc.steps.len() == MAX_STEPS {
            doc.steps.remove(0);
        }
        doc.steps.push(step);
    }

    /// Makes `edits`, which are in text order, as one undo step; the
    /// selections move with the text and the view stays.
    pub(super) fn change_text(
        &mut self,
        id: DocId,
        edits: &[(Range<usize>, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return;
        };
        let span = first.0.start..last.0.end;
        let Some(state) = self.doc(id).map(|d| d.state.clone()) else {
            return;
        };
        let scroll = state.read(cx).scroll_offset();
        let command = |text: &str, sels: &[Sel]| {
            let to = |offset| moved(offset, edits);
            let sels = sels.iter();
            let selections = sels
                .map(|s| Sel::new(to(s.range.start)..to(s.range.end), s.reversed))
                .collect();
            Some(Edit {
                span: span.clone(),
                text: joined(text, edits),
                selections,
            })
        };
        self.apply_edit(id, command, window, cx);
        state.update(cx, |state, cx| state.set_scroll_offset(scroll, cx));
    }

    /// Makes `edits`, which are in text order, as one undo step, and selects
    /// `selections` of the new text. The lines at the `main` one stay where
    /// they are on screen, whatever is added above them.
    pub(crate) fn insert_item(
        &mut self,
        id: DocId,
        edits: &[(Range<usize>, String)],
        main: usize,
        selections: Vec<Sel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else {
            return;
        };
        let span = first.0.start..last.0.end;
        let Some(state) = self.doc(id).map(|d| d.state.clone()) else {
            return;
        };
        let before = state.read(cx);
        let (scroll, line) = (before.scroll_offset(), before.line_height());
        let mut above = 0.;
        let command = |text: &str, _: &[Sel]| {
            let lines = |text: &str| text.matches('\n').count() as f32;
            for (range, part) in &edits[..main] {
                above += lines(part) - lines(&text[range.clone()]);
            }
            Some(Edit {
                text: joined(text, edits),
                span,
                selections,
            })
        };
        self.apply_edit(id, command, window, cx);
        if let Some(line) = line.filter(|_| above != 0.) {
            state.update(cx, |state, cx| {
                let now = state.scroll_offset();
                state.set_scroll_offset(point(now.x, scroll.y - line * above), cx)
            });
        }
    }

    /// After a change: when it was the Undo or the Redo of a command, its
    /// selections come back.
    pub(super) fn restore_selections(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(doc) = self.doc(id).filter(|d| !d.steps.is_empty()) else {
            return;
        };
        let state = doc.state.read(cx);
        let now = selections(state);
        let [only] = &now[..] else { return };
        let text = state.value();
        let sels = doc.steps.iter().rev().find_map(|step| {
            if only.range == step.span && !step.before.is_modified(&text) {
                Some(&step.selections_before)
            } else if only.range == (step.caret..step.caret) && !step.after.is_modified(&text) {
                Some(&step.selections_after)
            } else {
                None
            }
        });
        if let Some(sels) = sels.filter(|sels| **sels != now) {
            let (sels, state) = (sels.clone(), doc.state.clone());
            state.update(cx, |state, cx| select(state, &sels, cx));
        }
    }

    /// Sets the selections and returns them as the editor keeps them.
    fn set_selections(&self, id: DocId, sels: &[Sel], cx: &mut Context<Self>) -> Vec<Sel> {
        let Some(doc) = self.doc(id) else {
            return Vec::new();
        };
        doc.state.clone().update(cx, |state, cx| {
            select(state, sels, cx);
            selections(state)
        })
    }

    pub fn cursors_to_line_ends(&mut self, id: DocId, cx: &mut Context<Self>) {
        let text = self.text(id, cx).unwrap_or_default();
        let ends = edit::line_ends(&text, &self.selections(id, cx));
        self.set_selections(id, &ends, cx);
    }

    /// Selects the word at each cursor; then, or from a selection, the next
    /// occurrence as well.
    pub fn add_next_occurrence(&mut self, id: DocId, cx: &mut Context<Self>) {
        let text = self.text(id, cx).unwrap_or_default();
        let mut sels = self.selections(id, cx);
        let Some((needle, whole_word)) = self.needle(id, &text, &sels) else {
            return;
        };
        if sels[0].range.is_empty() {
            for sel in &mut sels {
                if sel.range.is_empty()
                    && let Some(word) = edit::word_at(&text, sel.range.start)
                {
                    *sel = Sel::new(word, false);
                }
            }
        } else if let Some(next) = edit::next_occurrence(&text, &sels, &needle, whole_word) {
            sels.insert(0, Sel::new(next, false));
        }
        self.search(id, needle, whole_word, &sels, cx);
    }

    pub fn select_all_occurrences(&mut self, id: DocId, cx: &mut Context<Self>) {
        let text = self.text(id, cx).unwrap_or_default();
        let sels = self.selections(id, cx);
        let Some((needle, whole_word)) = self.needle(id, &text, &sels) else {
            return;
        };
        let all = edit::occurrences(&text, &needle, whole_word);
        let active = &sels[0].range;
        // The one the cursor is in stays the active one.
        let first = all
            .iter()
            .position(|r| r.start <= active.start && active.end <= r.end)
            .unwrap_or(0);
        let mut all: Vec<Sel> = all.into_iter().map(|r| Sel::new(r, false)).collect();
        if let Some(upto) = all.get_mut(..=first) {
            upto.rotate_right(1);
        }
        self.search(id, needle, whole_word, &all, cx);
    }

    /// What to look for, and whether only whole words match: what the
    /// running search looks for, the word at the cursor, or the selection.
    fn needle(&self, id: DocId, text: &str, sels: &[Sel]) -> Option<(String, bool)> {
        let running = self.doc(id)?.occurrences.as_ref();
        if let Some(search) = running.filter(|s| s.selections == sels) {
            return Some((search.needle.clone(), search.whole_word));
        }
        let active = sels.first()?.range.clone();
        if active.is_empty() {
            let word = edit::word_at(text, active.start)?;
            Some((text[word].to_owned(), true))
        } else {
            Some((text[active].to_owned(), false))
        }
    }

    fn search(
        &mut self,
        id: DocId,
        needle: String,
        whole_word: bool,
        sels: &[Sel],
        cx: &mut Context<Self>,
    ) {
        let selections = self.set_selections(id, sels, cx);
        if let Some(doc) = self.doc_mut(id) {
            doc.occurrences = Some(Occurrences {
                needle,
                whole_word,
                selections,
            });
        }
    }

    pub fn expand_selection(&mut self, id: DocId, cx: &mut Context<Self>) {
        let Some(path) = self.doc(id).map(|d| d.path.clone()) else {
            return;
        };
        let text = self.text(id, cx).unwrap_or_default();
        let not_code = strings_and_comments(&path, &text);
        let before = self.selections(id, cx);
        let larger: Vec<Sel> = before
            .iter()
            .map(|sel| edit::expand(&text, sel, &not_code))
            .collect();
        if larger == before {
            return;
        }
        let selections = self.set_selections(id, &larger, cx);
        let Some(doc) = self.doc_mut(id) else { return };
        let running = doc.expansion.take().filter(|e| e.selections == before);
        let mut steps = running.map(|e| e.steps).unwrap_or_default();
        steps.push(before);
        doc.expansion = Some(Expansion { steps, selections });
    }

    /// Takes back the last Expand Selection.
    pub fn shrink_selection(&mut self, id: DocId, cx: &mut Context<Self>) {
        let now = self.selections(id, cx);
        let expansion = self.doc_mut(id).and_then(|d| d.expansion.take());
        let Some(mut expansion) = expansion.filter(|e| e.selections == now) else {
            return;
        };
        let Some(before) = expansion.steps.pop() else {
            return;
        };
        expansion.selections = self.set_selections(id, &before, cx);
        if let Some(doc) = self.doc_mut(id) {
            doc.expansion = Some(expansion);
        }
    }

    /// Goes to the bracket that matches the one beside the cursor, or to the
    /// end of the pair around it.
    pub fn go_to_bracket(&mut self, id: DocId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.doc(id).map(|d| d.path.clone()) else {
            return;
        };
        let text = self.text(id, cx).unwrap_or_default();
        let not_code = strings_and_comments(&path, &text);
        let head = self.selections(id, cx).first().map(Sel::head);
        let to = head.and_then(|at| edit::matching_bracket(&text, at, &not_code));
        if let Some(to) = to
            && let Some(state) = self.doc(id).map(|d| d.state.clone())
        {
            let position = super::position_of(&text, to);
            state.update(cx, |state, cx| {
                state.set_cursor_position(position, window, cx)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use coris_project::edit::Sel;
    use gpui_kit::component::input::{Redo, Undo};
    use gpui_kit::{Action, TestAppContext};

    use crate::edit_commands::tests::*;
    use crate::files::tests::{open_proj, write};
    use crate::git_panel::tests::with;
    use crate::menus::*;

    fn commands() -> Vec<Box<dyn Action>> {
        vec![
            Box::new(ToggleLineComment),
            Box::new(ToggleBlockComment),
            Box::new(MoveLineUp),
            Box::new(MoveLineDown),
            Box::new(CopyLineUp),
            Box::new(CopyLineDown),
            Box::new(DuplicateSelection),
        ]
    }

    /// SC-005: every command, then one Undo: the same text, selections and
    /// bytes on disk; Redo is the command again.
    #[gpui_kit::test]
    fn one_undo_takes_a_command_back_with_its_selections(cx: &mut TestAppContext) {
        let files = [
            ("lf.rs", "one\n  é two\n🦀 three\nfour\n"),
            ("crlf.rs", "one\r\n  é two\r\n🦀 three\r\nfour\r\n"),
            ("end.rs", "one\n  é two\n🦀 three\nfour"),
        ];
        let o = open_proj(cx, |p| files.iter().for_each(|f| write(p, f.0, f.1)));
        for (name, bytes) in files {
            let id = open(cx, &o, name);
            let source = text(cx, &o);
            let crab = source.find('🦀').unwrap();
            let sets = [
                vec![(7..7, false)],
                vec![(6..crab + 4, true)],
                vec![
                    (crab..crab + 6, false),
                    (crab + 8..crab + 8, false),
                    (7..7, false),
                ],
            ];
            for sels in sets {
                for command in commands() {
                    let what = format!("{name} {} {sels:?}", command.name());
                    select(cx, &o, &sels);
                    let before = shown(cx, &o);
                    assert!(can(cx, &o, &*command));
                    let action = command.boxed_clone();
                    with(cx, o.window, |w, cx| w.dispatch_action(action, cx));
                    cx.run_until_parked();
                    with(cx, o.window, |_, _| {});
                    let after = shown(cx, &o);
                    assert_ne!(after.0, before.0, "{what}");
                    run(cx, &o, Undo);
                    assert_eq!(shown(cx, &o), before, "{what}");
                    run(cx, &o, Redo);
                    assert_eq!(shown(cx, &o), after, "{what}, again");
                    run(cx, &o, Undo);
                    assert_eq!(shown(cx, &o), before, "{what}, twice");
                }
            }
            act(cx, &o, |s, _, cx| {
                assert!(!s.editors.read(cx).is_modified(id));
                s.editors.update(cx, |e, cx| e.save(id, cx)).unwrap();
            });
            let saved = std::fs::read_to_string(o.proj().join(name)).unwrap();
            assert_eq!(saved, bytes);
        }
    }

    /// US2 by its keys.
    #[gpui_kit::test]
    fn the_keys_comment_move_and_copy_lines(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\nb\nc\nd\n"));
        let id = open(cx, &o, "a.rs");
        let comment = comment_key();
        select(cx, &o, &[(0..5, false)]);
        press(cx, &o, comment);
        assert_eq!(text(cx, &o), "// a\n// b\n// c\nd\n");
        act(cx, &o, |s, _, cx| {
            assert!(s.editors.read(cx).is_modified(id));
        });
        press(cx, &o, comment);
        assert_eq!(text(cx, &o), "a\nb\nc\nd\n");
        press(cx, &o, "alt-down");
        assert_eq!(text(cx, &o), "d\na\nb\nc\n");
        press(cx, &o, "alt-up");
        assert_eq!(text(cx, &o), "a\nb\nc\nd\n");
        select(cx, &o, &[(2..2, false)]);
        let [up, down] = copy_keys();
        press(cx, &o, down);
        assert_eq!(
            (text(cx, &o), place(cx, &o)),
            ("a\nb\nb\nc\nd\n".into(), (3, 1))
        );
        press(cx, &o, up);
        assert_eq!(place(cx, &o), (3, 1));
        assert_eq!(text(cx, &o), "a\nb\nb\nb\nc\nd\n");
    }

    #[gpui_kit::test]
    fn typing_beside_a_command_is_a_step_of_its_own(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\nb\n"));
        open(cx, &o, "a.rs");
        type_in(cx, &o, "x");
        run(cx, &o, MoveLineDown);
        type_in(cx, &o, "y");
        assert_eq!(text(cx, &o), "b\nxya\n");
        run(cx, &o, Undo);
        assert_eq!(text(cx, &o), "b\nxa\n");
        run(cx, &o, Undo);
        assert_eq!(text(cx, &o), "xa\nb\n");
        run(cx, &o, Undo);
        assert_eq!(text(cx, &o), "a\nb\n");
    }

    /// Deleting what a command inserted is not its Undo: the cursor stays.
    #[gpui_kit::test]
    fn deleting_a_comment_by_hand_leaves_the_cursor(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "abc\n"));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(2..2, false)]);
        run(cx, &o, ToggleLineComment);
        select(cx, &o, &[(3..3, false)]);
        for _ in 0..3 {
            press(cx, &o, "backspace");
        }
        assert_eq!(shown(cx, &o), ("abc\n".into(), vec![Sel::new(0..0, false)]));
    }

    /// Edge case: a file in two groups.
    #[gpui_kit::test]
    fn the_other_tab_of_the_file_follows(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\nb\nc\n"));
        let a = open(cx, &o, "a.rs");
        let twin = act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| e.open_twin(a, w, cx)).unwrap()
        });
        let other = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| {
                let editors = s.editors.read(cx);
                (
                    editors.text(twin, cx).unwrap(),
                    editors.cursor_line(twin, cx),
                )
            })
        };
        let line = other(cx).1;
        run(cx, &o, CopyLineDown);
        assert_eq!(other(cx), ("a\na\nb\nc\n".into(), line));
        run(cx, &o, Undo);
        assert_eq!(other(cx), ("a\nb\nc\n".into(), line));
    }

    #[gpui_kit::test]
    fn a_read_only_file_is_not_changed(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\nb\n"));
        let id = open_read_only(cx, &o, "a.rs");
        press(cx, &o, "alt-down");
        act(cx, &o, |s, w, cx| {
            s.editors.update(cx, |e, cx| {
                e.apply_edit(id, coris_project::edit::duplicate, w, cx)
            })
        });
        assert_eq!(text(cx, &o), "a\nb\n");
    }
}
