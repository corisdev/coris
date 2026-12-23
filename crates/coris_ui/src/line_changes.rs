//! The lines of the open files changed since the last commit
//! (`specs/068-editor-commands`, research R7), for Next Change and Previous
//! Change. The text in the tab counts, saved or not.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use coris_git::{FileText, Repository, changed_rows, next_change};
use coris_project::doc::{MAX_FILE_BYTES, normalize};
use gpui_kit::{App, Context, Task, Window};

use crate::Shell;
use crate::blame_view::EDIT_DELAY;
use crate::editor::DocId;

#[derive(Default)]
pub struct LineChanges {
    /// The changed rows of each file, as last read; they only decide whether
    /// the commands are enabled.
    rows: HashMap<DocId, Vec<Range<usize>>>,
    tasks: HashMap<DocId, Task<()>>,
}

/// The rows of `text` that differ from `path` at HEAD. A file that is not in
/// the last commit, or has no text there, has none.
fn read(repo: &dyn Repository, path: &Path, text: &str) -> Vec<Range<usize>> {
    let Ok(Some(head)) = repo.head_commit() else {
        return Vec::new();
    };
    let Ok(FileText::Text(old)) = repo.file_at(&head, path, MAX_FILE_BYTES) else {
        return Vec::new();
    };
    // Lines removed at the end leave a row past the last one.
    let last = text.matches('\n').count();
    changed_rows(&normalize(&old).0, text)
        .into_iter()
        .map(|r| r.start.min(last)..r.end)
        .collect()
}

impl Shell {
    pub(crate) fn has_line_changes(&self, id: DocId) -> bool {
        self.line_changes
            .rows
            .get(&id)
            .is_some_and(|rows| !rows.is_empty())
    }

    /// Reads the changed rows of the file being shown.
    pub(crate) fn line_changes_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.active_doc() {
            self.refresh_line_changes(id, Duration::ZERO, cx);
        }
    }

    /// The text of `id` changed: read again once typing pauses.
    pub(crate) fn line_changes_edited(&mut self, id: DocId, cx: &mut Context<Self>) {
        if self.active_doc() == Some(id) {
            self.refresh_line_changes(id, EDIT_DELAY, cx);
        }
    }

    /// Forgets the files that are closed.
    pub(crate) fn line_changes_prune(&mut self, cx: &App) {
        let editors = self.editors.read(cx);
        let open = |id: &DocId| editors.doc(*id).is_some();
        self.line_changes.rows.retain(|id, _| open(id));
        self.line_changes.tasks.retain(|id, _| open(id));
    }

    fn refresh_line_changes(&mut self, id: DocId, delay: Duration, cx: &mut Context<Self>) {
        let Some((_, repo, path)) = self.blame_repo(id, cx) else {
            self.line_changes.rows.remove(&id);
            self.line_changes.tasks.remove(&id);
            return;
        };
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let text = this.read_with(cx, |this, cx| this.editors.read(cx).text(id, cx));
            let Ok(Some(text)) = text else { return };
            let rows = cx
                .background_executor()
                .spawn(async move { read(&*repo, &path, &text) })
                .await;
            this.update(cx, |this, cx| {
                this.line_changes.tasks.remove(&id);
                if this.line_changes.rows.get(&id) != Some(&rows) {
                    this.line_changes.rows.insert(id, rows);
                    cx.notify();
                }
            })
            .ok();
        });
        self.line_changes.tasks.insert(id, task);
    }

    /// Next Change or Previous Change in the file being shown. The rows are
    /// read once more, so a write since they were read is seen.
    pub(crate) fn go_to_line_change(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.active_doc() else { return };
        let Some((_, repo, path)) = self.blame_repo(id, cx) else {
            return;
        };
        let Some(text) = self.editors.read(cx).text(id, cx) else {
            return;
        };
        let rows = cx
            .background_executor()
            .spawn(async move { read(&*repo, &path, &text) });
        cx.spawn_in(window, async move |this, cx| {
            let rows = rows.await;
            this.update_in(cx, |this, window, cx| {
                if this.active_doc() != Some(id) {
                    return;
                }
                let at = this.editors.read(cx).cursor_line(id, cx) as usize;
                if let Some(row) = next_change(&rows, at, forward) {
                    this.jump_to(id, row as u32, 0, window, cx);
                }
                this.line_changes.rows.insert(id, rows);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use crate::agent_sessions::window_tests::wait_until;
    use crate::edit_commands::tests::*;
    use crate::files::tests::{Opened, open_proj, write};
    use crate::menus::{NextChange, PreviousChange};
    use crate::palette::GoBack;

    fn wait_for_changes(cx: &mut TestAppContext, o: &Opened) {
        wait_until(cx, "the changes", |cx| can(cx, o, &NextChange));
    }

    /// Presses the key and waits for the cursor to be on `line`.
    fn goes(cx: &mut TestAppContext, o: &Opened, key: &str, line: u32) {
        press(cx, o, key);
        wait_until(cx, &format!("line {line}"), |cx| place(cx, o) == (line, 1));
    }

    /// US1.4, 1.5 and 1.8.
    #[gpui_kit::test]
    fn next_and_previous_change_walk_the_changes_since_the_commit(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let old = numbered(200);
        let o = open_proj(cx, |p| {
            write(p, "a.rs", &old);
            commit(p);
            let new = old
                .replace("line 10\n", "ten\n")
                .replace("line 100\nline 101\n", "")
                .replace("line 200\n", "end\n");
            write(p, "a.rs", &new);
        });
        open(cx, &o, "a.rs");
        wait_for_changes(cx, &o);
        goes(cx, &o, "alt-f3", 10);
        goes(cx, &o, "alt-f3", 100);
        goes(cx, &o, "alt-f3", 198);
        goes(cx, &o, "alt-f3", 10);
        goes(cx, &o, "shift-alt-f3", 198);
        goes(cx, &o, "shift-alt-f3", 100);
        run(cx, &o, GoBack);
        assert_eq!(place(cx, &o), (198, 1));

        // The text in the tab counts, saved or not.
        go(cx, &o, 50);
        type_in(cx, &o, "x");
        go(cx, &o, 20);
        goes(cx, &o, "alt-f3", 50);
    }

    /// The ends of the file, CRLF at the commit, and staging.
    #[gpui_kit::test]
    fn removed_ends_and_crlf_are_no_trouble(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let o = open_proj(cx, |p| {
            write(p, "end.rs", "a\nb\nc\nd");
            write(p, "crlf.rs", "\u{feff}a\r\nb\r\nc\r\n");
            commit(p);
            write(p, "end.rs", "a\nb");
            write(p, "crlf.rs", "\u{feff}a\r\nB\r\nc\r\n");
            git(p, &["add", "."]);
        });
        open(cx, &o, "end.rs");
        wait_for_changes(cx, &o);
        goes(cx, &o, "alt-f3", 2);
        open(cx, &o, "crlf.rs");
        wait_for_changes(cx, &o);
        goes(cx, &o, "alt-f3", 2);
    }

    /// Edge case: nothing to visit.
    #[gpui_kit::test]
    fn a_file_with_no_changes_or_no_commit_has_none(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let o = open_proj(cx, |p| {
            write(p, "same.rs", "a\n");
            write(p, "other.rs", "a\n");
            commit(p);
            write(p, "new.rs", "a\n");
            write(p, "other.rs", "b\n");
        });
        open(cx, &o, "other.rs");
        wait_for_changes(cx, &o);
        for name in ["same.rs", "new.rs"] {
            let id = open(cx, &o, name);
            wait_until(cx, "the read", |cx| {
                act(cx, &o, |s, _, _| s.line_changes.rows.contains_key(&id))
            });
            assert!(!can(cx, &o, &NextChange), "{name}");
            assert!(!can(cx, &o, &PreviousChange), "{name}");
        }
        // Typing makes the first change.
        open(cx, &o, "same.rs");
        type_in(cx, &o, "x");
        cx.executor()
            .advance_clock(super::EDIT_DELAY + std::time::Duration::from_millis(10));
        wait_for_changes(cx, &o);
    }

    #[gpui_kit::test]
    fn without_a_repository_there_are_none(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "a\n"));
        open(cx, &o, "a.rs");
        assert!(!can(cx, &o, &NextChange));
    }

    /// US1.6: a diff tab in front moves as its toolbar does.
    #[gpui_kit::test]
    fn a_diff_tab_moves_between_its_changes(cx: &mut TestAppContext) {
        let old = numbered(60);
        let o = open_proj(cx, |p| {
            write(p, "a.rs", &old);
            write(
                p,
                "b.rs",
                &old.replace("line 5\n", "x\n").replace("line 50\n", "y\n"),
            );
        });
        let (a, b) = (o.proj().join("a.rs"), o.proj().join("b.rs"));
        let id = act(cx, &o, |s, _, cx| {
            s.open_comparison(&a, &b, true, cx).unwrap()
        });
        cx.run_until_parked();
        let current = |cx: &mut TestAppContext| {
            act(cx, &o, |s, _, cx| s.diffs.read(cx).tab(id).unwrap().current)
        };
        run(cx, &o, NextChange);
        assert_eq!(current(cx), Some((0, 0)));
        run(cx, &o, NextChange);
        assert_eq!(current(cx), Some((0, 1)));
        run(cx, &o, PreviousChange);
        assert_eq!(current(cx), Some((0, 0)));
    }
}
