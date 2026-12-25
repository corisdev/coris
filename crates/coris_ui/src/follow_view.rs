//! Following the agent in the editor (`030` User Story 1): while a turn
//! runs, the file and line the agent reads or edits open in a preview tab
//! of the group right of the chat. The composer keeps the focus. What to
//! show and when is `coris_agent::Follow`'s; this module moves the editor.

use std::time::Instant;

use coris_agent::{FOLLOW_STEP, FollowTarget, SessionId};
use coris_workspace::groups::Side;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};

use crate::editor::DocId;
use crate::groups_view::movable;
use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};
use crate::{CenterTab, Shell};

/// What the bar on the followed editor says.
#[derive(Clone)]
pub struct FollowBar {
    pub session: SessionId,
    pub agent: String,
    pub verb: &'static str,
    /// `<file>:<line>`.
    pub place: String,
    pub paused: bool,
}

impl Shell {
    /// The selected session's place changed, or its step ended: the editor
    /// moves to it when due, else a timer comes back at the next step.
    pub(crate) fn follow_tick(
        &mut self,
        id: &SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.agents.read(cx).selected_id() == Some(id);
        let (due, waiting, ended) = self.agents.update(cx, |a, _| {
            let Some(s) = a.session_mut(id) else {
                return (None, false, true);
            };
            let ended = s.follow.shown().is_none() && !s.follow.waiting();
            if !selected || !s.info.follow {
                return (None, false, ended);
            }
            (s.follow.due(Instant::now()), s.follow.waiting(), ended)
        });
        if let Some(target) = due {
            self.follow_to(id, &target, window, cx);
        } else if ended {
            self.follow_clear(id, cx);
        }
        if waiting && !self.follow_timer {
            self.follow_timer = true;
            let id = id.clone();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(FOLLOW_STEP).await;
                this.update_in(cx, |this, window, cx| {
                    this.follow_timer = false;
                    this.follow_tick(&id, window, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    /// Shows `target` in the group right of the chat's group, without
    /// moving the focus (`030` R3).
    pub(crate) fn follow_to(
        &mut self,
        session: &SessionId,
        target: &FollowTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A file that is not there is skipped; the last one stays.
        if !target.path.is_file() {
            return;
        }
        let chat = self.groups.main();
        let beside = (self.groups.len() > 1).then(|| {
            if chat + 1 < self.groups.len() {
                chat + 1
            } else {
                chat - 1
            }
        });
        // A normal tab of the file in that group, else the preview tab.
        let open = self.editors.read(cx).docs_of(&target.path);
        let local = beside.and_then(|g| {
            open.iter()
                .copied()
                .find(|d| self.groups.groups()[g].tabs.contains(&CenterTab::File(*d)))
        });
        let id = match local {
            Some(id) => id,
            None if !open.is_empty() => {
                let twin = self
                    .editors
                    .update(cx, |e, cx| e.open_twin(open[0], window, cx));
                match twin {
                    Some(id) => id,
                    None => return,
                }
            }
            None => {
                let old = beside.map_or_else(Vec::new, |g| self.preview_tabs(g, cx));
                let opened = self
                    .editors
                    .update(cx, |e, cx| e.open_preview(&target.path, &old, window, cx));
                match opened {
                    Ok(id) => id,
                    Err(_) => return,
                }
            }
        };
        let previous = self.follow_doc.replace((session.clone(), id));
        if let Some((_, old)) = previous.filter(|(_, old)| *old != id) {
            self.editors.read(cx).set_follow_row(old, None);
        }
        let row = target.line.saturating_sub(1);
        // Placing the caret focuses the editor: the focus goes back.
        let focused = window.focused(cx);
        self.editors.update(cx, |e, cx| {
            e.set_pending(id, row, 0, cx);
            e.show(id, window, cx);
            e.set_follow_row(id, Some(row as usize));
        });
        match focused {
            Some(handle) => window.focus(&handle, cx),
            None => window.blur(cx),
        }
        // Placing the tab focuses its group: the focus goes back.
        let front = self.center;
        let tab = CenterTab::File(id);
        match beside {
            Some(g) => {
                self.groups.move_to(tab, g);
            }
            None => {
                self.groups.split(tab, chat, Side::Right);
            }
        }
        let back = if movable(front) {
            self.groups.owner(&front)
        } else {
            self.groups.main()
        };
        self.groups.activate(back, front);
        self.groups_follow(cx);
        self.sync_doc_watches(cx);
        self.save_layout(cx);
        cx.notify();
    }

    /// The turn ended or following stopped: the mark and the bar go; the
    /// tabs stay.
    pub(crate) fn follow_clear(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        if let Some((_, doc)) = self.follow_doc.take_if(|(s, _)| s == session) {
            self.editors.read(cx).set_follow_row(doc, None);
            cx.notify();
        }
    }

    /// The user scrolled, clicked or typed in `doc`: following pauses
    /// (`030` US1.6).
    pub(crate) fn follow_input(&mut self, doc: DocId, cx: &mut Context<Self>) {
        let Some((session, _)) = self.follow_doc.clone().filter(|(_, d)| *d == doc) else {
            return;
        };
        self.agents.update(cx, |a, cx| {
            if let Some(s) = a.session_mut(&session)
                && !s.follow.paused()
            {
                s.follow.pause();
                cx.notify();
            }
        });
        cx.notify();
    }

    /// "Paused, click to resume": back to the latest place at once.
    pub(crate) fn follow_resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((session, _)) = self.follow_doc.clone() else {
            return;
        };
        let target = self.agents.update(cx, |a, _| {
            a.session_mut(&session)
                .and_then(|s| s.follow.resume(Instant::now()))
        });
        if let Some(target) = target {
            self.follow_to(&session, &target, window, cx);
        }
        cx.notify();
    }

    /// Following on or off for `session` (the crosshair, Stop, the menu
    /// and Ctrl Enter). Off clears the mark and the bar.
    pub(crate) fn toggle_follow(&mut self, session: &SessionId, cx: &mut Context<Self>) {
        let on = self.agents.update(cx, |a, cx| a.toggle_follow(session, cx));
        if !on {
            self.follow_clear(session, cx);
        }
        cx.notify();
    }

    /// The bar for the file view of `doc`, while it shows a followed place.
    pub(crate) fn follow_bar_of(&self, doc: DocId, cx: &App) -> Option<FollowBar> {
        let (session, _) = self.follow_doc.as_ref().filter(|(_, d)| *d == doc)?;
        let s = self.agents.read(cx).session(session)?;
        let shown = s.follow.shown()?;
        let name = shown
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(FollowBar {
            session: session.clone(),
            agent: s.info.agent_name.clone(),
            verb: shown.verb,
            place: format!("{name}:{}", shown.line),
            paused: s.follow.paused(),
        })
    }
}

/// The bar on top of the followed editor (`030` contracts/ui.md).
pub(crate) fn follow_bar(bar: FollowBar, cx: &mut Context<Shell>) -> AnyElement {
    let mono = Fonts::mono(cx);
    let session = bar.session.clone();
    let base = div()
        .id("follow-bar")
        .h(size(theme::BANNER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .px(size(theme::SPACE_16))
        .bg(color(theme::APPROVAL_BACKGROUND))
        .border_b_1()
        .border_color(color(theme::APPROVAL_BORDER))
        .text_size(theme::text(theme::TEXT_SM))
        .text_color(color(theme::AGENT))
        .child(codicon(
            Codicon::Target,
            theme::ICON_SIZE_SMALL,
            theme::AGENT,
        ));
    let text = if bar.paused {
        "Paused, click to resume".to_owned()
    } else {
        format!("Following {}", bar.agent)
    };
    base.aria_label(text.clone())
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .child(text),
        )
        .when(!bar.paused, |this| {
            this.child(div().text_color(color(theme::MUTED)).child(bar.verb))
                .child(
                    div()
                        .id("follow-place")
                        .font_family(mono)
                        .text_size(theme::code(theme::TEXT_SM))
                        .text_color(color(theme::FOREGROUND))
                        .aria_label(bar.place.clone())
                        .child(bar.place.clone())
                        .test_support(),
                )
        })
        .when(bar.paused, |this| {
            this.cursor_pointer().on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.follow_resume(window, cx)),
            )
        })
        .child(div().flex_1())
        .child(
            chip()
                .id("follow-stop")
                .cursor_pointer()
                .child("Stop")
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.toggle_follow(&session, cx)
                }))
                .test_support(),
        )
        .test_support()
        .into_any_element()
}
