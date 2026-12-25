//! One file of two attempts beside their common base (`066` US2.3): three
//! read-only panes with level rows that scroll as one, or the reason why the
//! file cannot be shown.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use coris_git::{Chunk, ChunkKind, FileText, MergeLayout, Pane};
use coris_project::doc::{MAX_FILE_BYTES, OpenError, read_text};
use gpui_kit::component::input::{
    LineDecoration, LineDecorationCollection, LineDecorationProvider,
};
use gpui_kit::{
    App, Context, ElementId, Hsla, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
    relative,
};

use crate::synced_panes::{SyncedPanes, line_bytes};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, code_editor};

/// Base, the left attempt, the right attempt.
const PANES: [Pane; 3] = [Pane::Base, Pane::Current, Pane::Incoming];

/// The three texts in the order of [`PANES`], `None` where the version does
/// not have the file, and their chunks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Versions {
    texts: [Option<String>; 3],
    chunks: Vec<Chunk>,
}

/// Reads a file at the commit `base` and in two worktrees; `Err` says why it
/// cannot be shown. Not for the UI thread.
pub(crate) fn read_versions(
    path: &Path,
    base: &str,
    left: &Path,
    right: &Path,
) -> Result<Versions, String> {
    use coris_git::Repository as _;
    let name = path.display();
    let base = coris_git::GitRepository::open(left)
        .and_then(|r| r.file_at(&coris_git::CommitId(base.to_owned()), path, MAX_FILE_BYTES))
        .map_err(|e| e.to_string())?;
    let base = match base {
        FileText::Text(text) => Some(text),
        FileText::Missing => None,
        FileText::Binary => return Err(format!("{name} is a binary file.")),
        FileText::TooLarge => return Err(format!("{name} is too large to compare.")),
    };
    let read = |root: &Path| {
        let file = root.join(path);
        if !file.exists() {
            return Ok(None);
        }
        read_text(&file)
            .map(|l| Some(l.text))
            .map_err(|e: OpenError| e.to_string())
    };
    // Only the lines' own text counts, not their endings.
    let texts = [base, read(left)?, read(right)?].map(|text| {
        text.map(|t| {
            t.strip_prefix('\u{feff}')
                .unwrap_or(&t)
                .replace("\r\n", "\n")
        })
    });
    let [b, l, r] = texts.each_ref().map(|t| t.as_deref().unwrap_or_default());
    let chunks = coris_git::merge_chunks(b, l, r);
    Ok(Versions { texts, chunks })
}

/// The lines an attempt changed, in its pane; none in Base.
fn changed_lines(chunks: &[Chunk], pane: Pane) -> Vec<Range<usize>> {
    chunks
        .iter()
        .filter_map(|c| match (pane, c.kind) {
            (Pane::Current, ChunkKind::Current | ChunkKind::Both | ChunkKind::Conflict) => {
                Some(c.current.clone())
            }
            (Pane::Incoming, ChunkKind::Incoming | ChunkKind::Both | ChunkKind::Conflict) => {
                Some(c.incoming.clone())
            }
            _ => None,
        })
        .filter(|lines| !lines.is_empty())
        .collect()
}

/// Tints the lines an attempt changed.
struct ChangedRows(Vec<Range<usize>>);

impl LineDecorationProvider for ChangedRows {
    fn line_decorations(&self, rows: Range<usize>, _: &App) -> Vec<LineDecoration> {
        let mut tint: Hsla = color(theme::MERGE_CHANGE).into();
        tint.a = theme::MERGE_CHANGE_ALPHA;
        self.0
            .iter()
            .flat_map(|r| r.start.max(rows.start)..r.end.min(rows.end))
            .map(|row| LineDecoration::new(row).with_background(tint))
            .collect()
    }
}

pub(crate) struct CompareFile {
    path: PathBuf,
    /// "Base", then "<letter> · <agent>" of the two attempts.
    names: [String; 3],
    read: Result<Versions, String>,
    panes: SyncedPanes,
    _changed: Vec<LineDecorationCollection>,
}

impl CompareFile {
    /// `scroll_y` is where a view this one takes the place of was.
    pub(crate) fn new(
        path: PathBuf,
        names: [String; 3],
        read: Result<Versions, String>,
        scroll_y: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panes = SyncedPanes::at(scroll_y);
        let mut changed = Vec::new();
        if let Ok(versions) = &read {
            let chunks = &versions.chunks;
            panes.set_layout(MergeLayout::of_chunks(chunks));
            for (pane, text) in PANES.into_iter().zip(&versions.texts) {
                let text = text.as_deref().unwrap_or_default();
                let state = panes.add(pane, text, &path, window, cx);
                changed.push(state.update(cx, |state, cx| {
                    let rows = Rc::new(ChangedRows(changed_lines(chunks, pane)));
                    state.create_line_decorations_collection(rows, cx)
                }));
                cx.observe(&state, |this, state, cx| {
                    if this.panes.moved(&state, cx) {
                        cx.notify();
                    }
                })
                .detach();
            }
            // Where both changed the same lines and differ.
            let ticks = |pane: Pane| {
                let ix = PANES.iter().position(|p| *p == pane).unwrap_or(0);
                let lines = chunks
                    .iter()
                    .filter(|c| c.kind == ChunkKind::Conflict)
                    .map(|c| match pane {
                        Pane::Current => &c.current,
                        Pane::Incoming => &c.incoming,
                        _ => &c.base,
                    });
                line_bytes(versions.texts[ix].as_deref().unwrap_or_default(), lines)
            };
            panes.refresh(ticks, cx);
        }
        Self {
            path,
            names,
            read,
            panes,
            _changed: changed,
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn scroll_y(&self) -> f64 {
        self.panes.scroll_y()
    }

    /// The panes' editors: Base, then the attempts.
    #[cfg(test)]
    pub(crate) fn states(&self) -> Vec<gpui_kit::Entity<gpui_kit::component::input::EditorState>> {
        self.panes.iter().map(|p| p.state.clone()).collect()
    }

    /// It shows exactly this already.
    pub(crate) fn shows(
        &self,
        path: &Path,
        names: &[String; 3],
        read: &Result<Versions, String>,
    ) -> bool {
        self.path == path && self.names == *names && self.read == *read
    }
}

impl Render for CompareFile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mono = Fonts::mono(cx);
        let body = match &self.read {
            Err(reason) => div()
                .id("compare-file-reason")
                .text_color(color(theme::MUTED))
                .aria_label(reason.clone())
                .child(reason.clone())
                .test_support()
                .into_any_element(),
            Ok(versions) => {
                let mut panes = div()
                    .id("compare-three-way")
                    .h(size(theme::COMPARE_VIEW_HEIGHT))
                    .flex()
                    .border_1()
                    .border_color(color(theme::BORDER));
                for (i, view) in self.panes.iter().enumerate() {
                    let name = match versions.texts[i] {
                        Some(_) => self.names[i].clone(),
                        None => format!("{} \u{b7} Not in this version", self.names[i]),
                    };
                    let mut column = div().flex_1().min_w_0().h_full().flex().flex_col();
                    if i > 0 {
                        column = column.border_l_1().border_color(color(theme::BORDER));
                    }
                    panes = panes.child(
                        column
                            .child(
                                div()
                                    .id(ElementId::Name(format!("compare-pane-name-{i}").into()))
                                    .h(size(theme::MERGE_PANE_HEADER_HEIGHT))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .px(size(theme::SPACE_10))
                                    .bg(color(theme::PANEL))
                                    .border_b_1()
                                    .border_color(color(theme::BORDER))
                                    .text_color(color(theme::FOREGROUND_BRIGHT))
                                    .aria_label(name.clone())
                                    .child(div().truncate().child(name))
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(format!("compare-pane-{i}").into()))
                                    .flex_1()
                                    .min_h_0()
                                    .font_family(mono.clone())
                                    .text_size(theme::code(theme::TEXT_MERGE_CODE))
                                    .child(code_editor(&view.state).h(relative(1.)))
                                    .test_support(),
                            ),
                    );
                }
                panes.test_support().into_any_element()
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_6))
            .child(
                div()
                    .font_family(mono)
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(self.path.display().to_string()),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_sessions::window_tests::git;
    use crate::files::tests::write;

    /// A repository with one commit, a worktree of it and the commit's id.
    fn two(setup: impl FnOnce(&Path)) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir(&a).unwrap();
        setup(&a);
        write(&a, "README.md", "# proj\n");
        git(&a, &["init", "-q", "-b", "main"]);
        git(&a, &["add", "-A"]);
        git(&a, &["commit", "-q", "-m", "one"]);
        git(&a, &["worktree", "add", "-q", "-b", "b", "../b"]);
        (dir, a, b)
    }

    fn head(dir: &Path) -> String {
        use coris_git::Repository as _;
        let repo = coris_git::GitRepository::open(dir).unwrap();
        repo.head_commit().unwrap().unwrap().0
    }

    #[test]
    fn a_file_new_in_one_attempt_is_missing_in_the_others() {
        let (_dir, a, b) = two(|_| {});
        write(&a, "new.txt", "x\r\ny\r\n");
        let read = read_versions(Path::new("new.txt"), &head(&a), &a, &b).unwrap();
        assert_eq!(read.texts, [None, Some("x\ny\n".to_owned()), None]);
        let [only] = &changed_lines(&read.chunks, Pane::Current)[..] else {
            panic!("one run");
        };
        assert_eq!(*only, 0..2);
        assert!(changed_lines(&read.chunks, Pane::Incoming).is_empty());
    }

    #[test]
    fn line_endings_alone_are_no_change() {
        let (_dir, a, b) = two(|a| write(a, "crlf.txt", "x\r\ny\r\n"));
        write(&b, "crlf.txt", "x\ny\nz\n");
        let read = read_versions(Path::new("crlf.txt"), &head(&a), &a, &b).unwrap();
        assert!(changed_lines(&read.chunks, Pane::Current).is_empty());
        let [only] = &changed_lines(&read.chunks, Pane::Incoming)[..] else {
            panic!("one run");
        };
        assert_eq!(*only, 2..3);
    }

    #[test]
    fn a_binary_file_says_why_it_is_not_shown() {
        let (_dir, a, b) = two(|a| write(a, "data", "a\0b"));
        let base = head(&a);
        let read = read_versions(Path::new("data"), &base, &a, &b);
        assert_eq!(read, Err("data is a binary file.".to_owned()));
        // Binary only in an attempt.
        write(&b, "README.md", "a\0b");
        let read = read_versions(Path::new("README.md"), &base, &a, &b);
        assert_eq!(read, Err("README.md is a binary file.".to_owned()));
    }
}
