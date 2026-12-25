//! The composer's "@" menu and its tokens (`028` US5): files, other
//! sessions, the changes, the terminals and a URL, offered as far as the
//! workspace and the agent allow. A pick becomes an inline token that
//! moves and deletes as one character.
//!
//! What a mention means, and what the agent gets for it, lives in
//! `coris_agent` (`mention_kinds`, `resolve_mention`); this file gathers
//! what the workspace has and draws the menu.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use coris_agent::{
    Mention, MentionInput, MentionKind, MentionSources, MentionTarget, SessionId, TERMINAL_LINES,
    TokenKind, TriggerKind, changes_base, mention_kinds, resolve_mention, trigger_at,
};
use gpui_kit::component::input::InlineToken;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, ElementId, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::Shell;
use crate::composer::ComposerMenu;
use crate::theme::{self, color, size};

/// Rows of one kind that the menu lists at most.
const FILE_ROWS: usize = 6;
const SESSION_ROWS: usize = 3;

/// One line of the menu.
#[derive(Clone, Debug, PartialEq)]
pub struct MentionRow {
    pub kind: MentionKind,
    /// The chip's text.
    pub label: String,
    /// What is shown after it.
    pub detail: String,
    pub target: MentionTarget,
}

impl MentionRow {
    fn mention(&self) -> Mention {
        Mention {
            kind: self.kind,
            label: self.label.clone(),
            target: self.target.clone(),
        }
    }
}

/// The "@" menu while it is open: where the "@" is, what follows it, the
/// rows and the highlighted one.
#[derive(Clone, Debug, Default)]
pub struct MentionMenu {
    pub start: usize,
    pub pick: usize,
    pub rows: Vec<MentionRow>,
}

/// What the workspace holds, as the rows are built from it.
pub struct Sources<'a> {
    pub folder: &'a Path,
    /// Folder-relative paths.
    pub files: &'a [String],
    pub sessions: Vec<(SessionId, String)>,
    pub terminals: Vec<(u64, String)>,
    pub changes: bool,
}

fn heading(kind: MentionKind) -> &'static str {
    match kind {
        MentionKind::File | MentionKind::FileRange => "FILES",
        MentionKind::Symbol => "SYMBOLS",
        MentionKind::Session => "SESSIONS",
        MentionKind::Problems => "PROBLEMS",
        MentionKind::Changes => "CHANGES",
        MentionKind::Terminal => "TERMINAL",
        MentionKind::Url => "URL",
    }
}

fn heading_id(kind: MentionKind) -> &'static str {
    match kind {
        MentionKind::File | MentionKind::FileRange => "mention-heading-files",
        MentionKind::Symbol => "mention-heading-symbols",
        MentionKind::Session => "mention-heading-sessions",
        MentionKind::Problems => "mention-heading-problems",
        MentionKind::Changes => "mention-heading-changes",
        MentionKind::Terminal => "mention-heading-terminal",
        MentionKind::Url => "mention-heading-url",
    }
}

/// A file's name, with its lines when only those are meant.
pub(crate) fn file_label(
    path: &std::path::Path,
    lines: Option<&std::ops::RangeInclusive<u32>>,
) -> String {
    match lines {
        Some(lines) => coris_agent::EditorCopy {
            path: path.to_path_buf(),
            lines: lines.clone(),
            text: String::new(),
        }
        .label(),
        None => path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    }
}

/// The rows an "@" query lists, kind by kind, only for the kinds on offer.
pub fn rows(kinds: &[MentionKind], sources: &Sources, query: &str) -> Vec<MentionRow> {
    let q = query.to_lowercase();
    let mut out = Vec::new();
    for kind in kinds {
        match kind {
            MentionKind::File => {
                let name = |p: &str| p.rsplit('/').next().unwrap_or(p).to_lowercase();
                let mut hits: Vec<&String> = sources
                    .files
                    .iter()
                    .filter(|p| q.is_empty() || p.to_lowercase().contains(&q))
                    .collect();
                hits.sort_by_key(|p| (!name(p).starts_with(&q), p.len()));
                for path in hits.into_iter().take(FILE_ROWS) {
                    out.push(MentionRow {
                        kind: *kind,
                        label: path.rsplit('/').next().unwrap_or(path).to_owned(),
                        detail: path.clone(),
                        target: MentionTarget::Path(sources.folder.join(path)),
                    });
                }
            }
            MentionKind::Session => {
                for (id, title) in sources
                    .sessions
                    .iter()
                    .filter(|(_, t)| q.is_empty() || t.to_lowercase().contains(&q))
                    .take(SESSION_ROWS)
                {
                    out.push(MentionRow {
                        kind: *kind,
                        label: title.clone(),
                        detail: String::new(),
                        target: MentionTarget::Session(id.clone()),
                    });
                }
            }
            MentionKind::Changes if sources.changes && "changes".starts_with(&q) => {
                out.push(MentionRow {
                    kind: *kind,
                    label: "changes".into(),
                    detail: "the working tree against its base".into(),
                    target: MentionTarget::Folder(sources.folder.to_path_buf()),
                });
            }
            MentionKind::Terminal => {
                for (id, name) in sources.terminals.iter().filter(|(_, n)| {
                    q.is_empty() || n.to_lowercase().contains(&q) || "terminal".starts_with(&q)
                }) {
                    out.push(MentionRow {
                        kind: *kind,
                        label: format!("terminal {id}"),
                        detail: name.clone(),
                        target: MentionTarget::Terminal(*id),
                    });
                }
            }
            MentionKind::Url if q.starts_with("http") => {
                out.push(MentionRow {
                    kind: *kind,
                    label: query.to_owned(),
                    detail: "link".into(),
                    target: MentionTarget::Url(query.to_owned()),
                });
            }
            _ => {}
        }
    }
    out
}

/// The menu itself, opening upward above the field.
pub fn menu(menu: &MentionMenu, id: &SessionId, cx: &mut Context<Shell>) -> AnyElement {
    let mut body = div().flex().flex_col();
    let mut last = None;
    for (i, row) in menu.rows.iter().enumerate() {
        if last != Some(heading(row.kind)) {
            last = Some(heading(row.kind));
            body = body.child(
                div()
                    .id(heading_id(row.kind))
                    .aria_label(heading(row.kind))
                    .px(size(theme::SPACE_12))
                    .py(size(theme::SPACE_6))
                    .text_size(theme::text(theme::TEXT_XS))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(theme::MUTED))
                    .child(heading(row.kind))
                    .test_support(),
            );
        }
        body = body.child(
            div()
                .id(ElementId::Name(format!("mention-{i}").into()))
                .aria_label(row.label.clone())
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .flex()
                .gap(size(theme::SPACE_8))
                .cursor_pointer()
                .when(i == menu.pick, |r| r.bg(color(theme::SELECTED)))
                .hover(|r| r.bg(color(theme::BORDER_STRONG)))
                .on_click({
                    let sid = id.clone();
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.pick_mention(&sid, Some(i), window, cx);
                    })
                })
                .child(
                    div()
                        .text_color(color(theme::FOREGROUND_BRIGHT))
                        .child(row.label.clone()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(row.detail.clone()),
                )
                .test_support(),
        );
    }
    if menu.rows.is_empty() {
        body = body.child(
            div()
                .id("mention-none")
                .px(size(theme::SPACE_12))
                .py(size(theme::SPACE_6))
                .text_color(color(theme::MUTED))
                .child("Nothing matches"),
        );
    }
    body.into_any_element()
}

/// How a token looks in the composer: a skill in purple, a mention in blue,
/// a mention whose target is gone in red.
pub fn token_element(token: &InlineToken, selected: bool, gone: &BTreeSet<String>) -> AnyElement {
    let tone = if token.id().starts_with("skill:") {
        theme::PURPLE
    } else if gone.contains(token.id().as_ref()) {
        theme::DANGER
    } else {
        theme::PRIMARY
    };
    div()
        .px(size(theme::SPACE_4))
        .rounded(size(theme::RADIUS_CHIP))
        .text_color(color(tone))
        .bg(color(tone).opacity(if selected {
            theme::SKILL_TOKEN_BACKGROUND_ALPHA * 2.
        } else {
            theme::SKILL_TOKEN_BACKGROUND_ALPHA
        }))
        .child(token.label().clone())
        .into_any_element()
}

impl Shell {
    /// The "@" being typed: opens the menu on its rows, or closes it.
    /// Returns whether the menu is now open.
    pub(crate) fn update_mention(&mut self, id: &SessionId, cx: &mut Context<Self>) -> bool {
        let agents = self.agents.read(cx);
        let Some(s) = agents.session(id) else {
            return false;
        };
        let (text, caret) = {
            let c = s.composer.read(cx);
            (c.value().to_string(), c.cursor())
        };
        let trigger = trigger_at(&text, caret).filter(|t| t.kind == TriggerKind::Mention);
        let Some(trigger) = trigger else {
            if s.menu == Some(ComposerMenu::Mention) {
                self.agents.update(cx, |a, cx| {
                    if let Some(s) = a.session_mut(id) {
                        s.menu = None;
                        s.mention = None;
                    }
                    cx.notify();
                });
            }
            return false;
        };
        let folder = s.info.folder.clone();
        let caps = s.info.caps.prompt;
        let sessions: Vec<(SessionId, String)> = agents
            .sessions()
            .iter()
            .filter(|o| o.info.id != *id && o.info.folder == folder && !o.info.read_only)
            .map(|o| (o.info.id.clone(), o.info.title.clone()))
            .collect();
        let terminals: Vec<(u64, String)> = self
            .terminals
            .tabs
            .iter()
            .map(|t| (t.id.0, t.label.to_string()))
            .collect();
        let changes = self
            .git
            .read(cx)
            .repos
            .iter()
            .any(|r| r.folder == folder && r.repo.diff_to("HEAD").is_ok());
        let cached = agents.mention_files.get(&folder).cloned();
        let available = MentionSources {
            files: folder.is_dir(),
            symbols: false,
            problems: false,
            sessions: !sessions.is_empty(),
            changes,
            terminal: !terminals.is_empty(),
        };
        let kinds = mention_kinds(&available, caps);
        let files = cached.clone().unwrap_or_default();
        let listed = rows(
            &kinds,
            &Sources {
                folder: &folder,
                files: &files,
                sessions,
                terminals,
                changes,
            },
            &trigger.query,
        );
        let pick_was = agents
            .session(id)
            .and_then(|s| s.mention.as_ref().map(|m| m.pick))
            .unwrap_or(0);
        let walk = cached.is_none() && !agents.mention_walking.contains(&folder);
        self.agents.update(cx, |a, cx| {
            if walk {
                a.mention_walking.insert(folder.clone());
            }
            if let Some(s) = a.session_mut(id) {
                let pick = pick_was.min(listed.len().saturating_sub(1));
                s.menu = Some(ComposerMenu::Mention);
                s.mention = Some(MentionMenu {
                    start: trigger.start,
                    pick,
                    rows: listed,
                });
            }
            cx.notify();
        });
        if walk {
            self.walk_mention_files(id.clone(), folder, cx);
        }
        true
    }

    /// A paste of text that is what an open editor has selected becomes a
    /// file-range chip such as "orders.rs:40–43" (US5.7). False when the
    /// paste matches no selection and goes in as text.
    pub(crate) fn paste_as_range(
        &mut self,
        id: &SessionId,
        pasted: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let copy = self.editors.read(cx).docs().iter().find_map(|doc| {
            let state = doc.state.read(cx);
            let selected = state.selected_range();
            if selected.is_empty() {
                return None;
            }
            let value = state.value();
            let text = value.get(selected.clone())?;
            let first = value[..selected.start].matches('\n').count() as u32 + 1;
            let last = first + text.trim_end_matches('\n').matches('\n').count() as u32;
            let copy = coris_agent::EditorCopy {
                path: doc.path.clone(),
                lines: first..=last,
                text: text.to_owned(),
            };
            copy.matches(pasted).then_some(copy)
        });
        let Some(copy) = copy else {
            return false;
        };
        let mention = Mention {
            kind: MentionKind::FileRange,
            label: copy.label(),
            target: MentionTarget::Range {
                path: copy.path.clone(),
                lines: copy.lines.clone(),
            },
        };
        let token = self.agents.update(cx, |a, _| {
            let s = a.session_mut(id)?;
            let token_id = format!("mention:{}", s.next_token);
            s.next_token += 1;
            s.token_kinds
                .insert(token_id.clone(), TokenKind::Mention(mention));
            Some((s.composer.clone(), token_id))
        });
        let Some((composer, token_id)) = token else {
            return false;
        };
        let token = InlineToken::new(token_id, format!("@{}", copy.label()));
        composer.update(cx, |c, cx| {
            if c.replace_with_token(token, window, cx).is_ok() {
                c.insert(" ", window, cx);
            }
        });
        true
    }

    /// A chip for `lines` of `path`, or the whole file, and then `tail`, at
    /// the end of session `id`'s composer, which takes the focus (`019`
    /// US3.6, `084` US4).
    pub(crate) fn append_file_mention(
        &mut self,
        id: &SessionId,
        path: PathBuf,
        lines: Option<std::ops::RangeInclusive<u32>>,
        tail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = file_label(&path, lines.as_ref());
        let (kind, target) = match lines {
            Some(lines) => (MentionKind::FileRange, MentionTarget::Range { path, lines }),
            None => (MentionKind::File, MentionTarget::Path(path)),
        };
        let mention = Mention {
            kind,
            label: label.clone(),
            target,
        };
        let token = self.agents.update(cx, |a, _| {
            let s = a.session_mut(id)?;
            let token_id = format!("mention:{}", s.next_token);
            s.next_token += 1;
            s.token_kinds
                .insert(token_id.clone(), TokenKind::Mention(mention));
            Some((s.composer.clone(), token_id))
        });
        let Some((composer, token_id)) = token else {
            return;
        };
        composer.update(cx, |c, cx| {
            let draft = c.value();
            let mut end = draft.len();
            if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
                c.set_selected_range(end..end, cx);
                c.insert(" ", window, cx);
                end += 1;
            }
            let token = InlineToken::new(token_id, format!("@{label}"));
            if c.replace_range_with_token(end..end, token, window, cx)
                .is_ok()
            {
                let end = c.value().len();
                c.set_selected_range(end..end, cx);
                c.insert(tail.to_owned(), window, cx);
            }
            c.focus(window, cx);
        });
    }

    /// Lists the folder's files in the background, for the "@" menu.
    fn walk_mention_files(&mut self, id: SessionId, folder: PathBuf, cx: &mut Context<Self>) {
        let walk_root = folder.clone();
        let task = cx.background_executor().spawn(async move {
            let found = std::sync::Mutex::new(Vec::<String>::new());
            let cancel = std::sync::atomic::AtomicBool::new(false);
            coris_project::files::list_files(&walk_root, true, &cancel, &|paths| {
                let mut found = found.lock().expect("file list lock");
                found.extend(
                    paths
                        .into_iter()
                        .map(|p| p.to_string_lossy().replace('\\', "/")),
                );
            });
            let mut files = found.into_inner().expect("file list lock");
            files.sort();
            files
        });
        cx.spawn(async move |this, cx| {
            let files = task.await;
            this.update(cx, |this, cx| {
                this.agents.update(cx, |a, _| {
                    a.mention_walking.remove(&folder);
                    a.mention_files.insert(folder, files);
                });
                let open = this
                    .agents
                    .read(cx)
                    .session(&id)
                    .is_some_and(|s| s.menu == Some(ComposerMenu::Mention));
                if open {
                    this.update_mention(&id, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Moves the "@" menu's highlight, wrapping.
    pub(crate) fn move_mention_pick(
        &mut self,
        id: &SessionId,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        self.agents.update(cx, |a, cx| {
            let Some(menu) = a.session_mut(id).and_then(|s| s.mention.as_mut()) else {
                return;
            };
            if menu.rows.is_empty() {
                return;
            }
            menu.pick = (menu.pick as isize + delta).rem_euclid(menu.rows.len() as isize) as usize;
            cx.notify();
        });
    }

    /// Turns the row at `ix` (the highlighted one when `None`) into a token
    /// in place of the "@" being typed; false when no row is listed there.
    pub(crate) fn pick_mention(
        &mut self,
        id: &SessionId,
        ix: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let picked = self.agents.update(cx, |a, cx| {
            let s = a.session_mut(id)?;
            let menu = s.mention.take()?;
            s.menu = None;
            cx.notify();
            let row = menu.rows.get(ix.unwrap_or(menu.pick))?.clone();
            let token_id = format!("mention:{}", s.next_token);
            s.next_token += 1;
            s.token_kinds
                .insert(token_id.clone(), TokenKind::Mention(row.mention()));
            let caret = s.composer.read(cx).cursor();
            Some((s.composer.clone(), menu.start..caret, token_id, row.label))
        });
        let Some((composer, range, token_id, label)) = picked else {
            return false;
        };
        let token = InlineToken::new(token_id, format!("@{label}"));
        composer.update(cx, |c, cx| {
            if c.replace_range_with_token(range, token, window, cx).is_ok() {
                c.insert(" ", window, cx);
            }
        });
        true
    }

    /// Reads what each mention points at, now, and freezes it for the
    /// agent (FR-012). A target that is gone stops the send and turns its
    /// chip red.
    pub(crate) fn resolve_mentions(
        &mut self,
        id: &SessionId,
        mentions: &[(String, Mention)],
        cx: &mut Context<Self>,
    ) -> Result<Vec<coris_agent::ResolvedContext>, String> {
        let mut resolved = Vec::new();
        for (index, (token, mention)) in mentions.iter().enumerate() {
            let input = self.mention_input(id, mention, cx);
            match resolve_mention(index, mention, input) {
                Ok(context) => resolved.push(context),
                Err(_) => {
                    self.agents.update(cx, |a, cx| {
                        if let Some(s) = a.session_mut(id) {
                            s.gone.insert(token.clone());
                        }
                        cx.notify();
                    });
                    return Err(format!("{} is no longer there", mention.label));
                }
            }
        }
        Ok(resolved)
    }

    fn mention_input(&self, id: &SessionId, mention: &Mention, cx: &App) -> MentionInput {
        let agents = self.agents.read(cx);
        match &mention.target {
            MentionTarget::Path(path) | MentionTarget::Range { path, .. } => {
                std::fs::read_to_string(path).map_or(MentionInput::Missing, MentionInput::Text)
            }
            MentionTarget::Session(other) => {
                agents.session(other).map_or(MentionInput::Missing, |s| {
                    MentionInput::Session(Box::new(coris_agent::SavedSession::from_live(
                        &s.info,
                        &s.conversation,
                        &s.review,
                    )))
                })
            }
            MentionTarget::Folder(folder) => {
                let base = agents.session(id).and_then(|s| match &s.info.workdir {
                    coris_agent::SessionWorkdir::Worktree { base, .. } => Some(base.clone()),
                    _ => None,
                });
                let rev = changes_base(base.as_deref()).to_owned();
                self.git
                    .read(cx)
                    .repos
                    .iter()
                    .find(|r| r.folder == *folder)
                    .and_then(|r| r.repo.diff_to(&rev).ok())
                    .map_or(MentionInput::Missing, |diffs| {
                        MentionInput::Diff(coris_git::patch_text(&diffs, usize::MAX))
                    })
            }
            MentionTarget::Terminal(n) => self
                .terminals
                .tabs
                .iter()
                .find(|t| t.id.0 == *n)
                .map_or(MentionInput::Missing, |t| {
                    MentionInput::Lines(t.pane.read(cx).terminal.last_lines(TERMINAL_LINES))
                }),
            MentionTarget::Url(_) => MentionInput::Missing,
        }
    }
}
