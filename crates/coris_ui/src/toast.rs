//! Toasts (`013-dialogs`, `Notifications.dc.html`): what happened and needs
//! no decision. They stack bottom right, newest at the bottom, at most three
//! with the older ones counted in "+N more". A toast leaves by itself after
//! five seconds that run only while it shows, the pointer is not over it and
//! no dialog is open; an error stays until dismissed.
//!
//! `show` is the one way in. Each window has one stack, which the shell
//! draws above everything else, dialogs included.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FontWeight, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, WindowId, div,
};

use crate::icons::{Codicon, codicon};
use crate::theme::{self, color, size};

/// What a toast's action does.
pub type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// How long a toast shows before it leaves by itself.
const LIFE: Duration = Duration::from_secs(5);
/// How many toasts show; older ones wait their turn.
const SHOWN: usize = 3;
/// How often the time left is counted down.
const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(not(any(test, feature = "visual-test")), allow(dead_code))]
pub enum Kind {
    /// Something was done: a `success` check. Often with Undo.
    Done,
    /// Something happened elsewhere, or is worth knowing: the caller's icon.
    Event,
    /// Something failed and no decision is needed: stays until dismissed.
    Error,
}

/// How long a toast shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Life {
    /// Five seconds, or until dismissed for an error.
    ByKind,
    /// Until dismissed or replaced.
    Stay,
    For(Duration),
}

/// One answer of a question.
#[derive(Clone)]
struct Choice {
    label: SharedString,
    /// The blue one, which Coris suggests.
    primary: bool,
    handler: Handler,
}

#[derive(Clone)]
pub struct Toast {
    kind: Kind,
    text: SharedString,
    detail: Option<SharedString>,
    /// The texts take the lines they need.
    wrap: bool,
    icon: Codicon,
    /// The icon's color.
    tint: u32,
    action: Option<(SharedString, Handler)>,
    /// The answers of a question, in a row below the texts.
    choices: Vec<Choice>,
    /// A toast with a key replaces the one with the same key in place
    /// (`053` research R7); its element ids are the key's.
    key: Option<SharedString>,
    life: Life,
    /// Runs when the user closes it with ×.
    on_dismiss: Option<Handler>,
}

// No caller offers Undo or reports an event with its own icon yet: which
// actions do is each owning spec's decision (`013` Assumptions). Until then
// only the tests and the design screenshots build these.
#[cfg_attr(not(any(test, feature = "visual-test")), allow(dead_code))]
impl Toast {
    fn new(kind: Kind, icon: Codicon, tint: u32, text: impl Into<SharedString>) -> Self {
        Self {
            kind,
            text: text.into(),
            detail: None,
            wrap: false,
            icon,
            tint,
            action: None,
            choices: Vec::new(),
            key: None,
            life: Life::ByKind,
            on_dismiss: None,
        }
    }

    /// Something was done; with `action`, it can be undone.
    pub fn done(text: impl Into<SharedString>) -> Self {
        Self::new(Kind::Done, Codicon::Check, theme::SUCCESS, text)
    }

    /// Something happened elsewhere, such as a session that finished.
    pub fn event(icon: Codicon, text: impl Into<SharedString>) -> Self {
        Self::new(Kind::Event, icon, theme::AGENT, text)
    }

    /// Something worth knowing that is not a failure.
    pub fn note(text: impl Into<SharedString>) -> Self {
        Self::new(Kind::Event, Codicon::Info, theme::PRIMARY, text)
    }

    /// Something the user should put right.
    pub fn warning(text: impl Into<SharedString>) -> Self {
        Self::new(Kind::Event, Codicon::Warning, theme::WARNING, text)
    }

    /// What failed; `detail` says why or where.
    pub fn error(text: impl Into<SharedString>) -> Self {
        Self::new(Kind::Error, Codicon::Error, theme::DANGER, text)
    }

    /// A second line.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Shows long texts whole instead of cutting them.
    pub fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    /// One action ("Undo", "Open", "Details"): pressing it runs `handler`
    /// and closes the toast.
    pub fn action(mut self, label: impl Into<SharedString>, handler: Handler) -> Self {
        self.action = Some((label.into(), handler));
        self
    }

    /// One of several answers, for a toast with a key: pressing it runs
    /// `handler` and closes the toast. Its id is `<key>-choice-<n>`.
    pub fn choice(
        mut self,
        label: impl Into<SharedString>,
        primary: bool,
        handler: Handler,
    ) -> Self {
        self.choices.push(Choice {
            label: label.into(),
            primary,
            handler,
        });
        self
    }

    /// Another icon, in the same color.
    pub fn icon(mut self, icon: Codicon) -> Self {
        self.icon = icon;
        self
    }

    /// Replaces the shown toast with the same key, keeping its place; it
    /// gets a × and its ids are `<key>`, `<key>-action`, `<key>-dismiss`.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Shows until dismissed or replaced.
    pub fn stay(mut self) -> Self {
        self.life = Life::Stay;
        self
    }

    /// Shows for `life` instead of five seconds.
    pub fn life(mut self, life: Duration) -> Self {
        self.life = Life::For(life);
        self
    }

    /// Runs `handler` when the user closes the toast with ×.
    pub fn on_dismiss(mut self, handler: Handler) -> Self {
        self.on_dismiss = Some(handler);
        self
    }

    fn same(&self, other: &Toast) -> bool {
        match (&self.key, &other.key) {
            (Some(a), Some(b)) => a == b,
            (None, None) => {
                self.kind == other.kind && self.text == other.text && self.detail == other.detail
            }
            _ => false,
        }
    }

    /// The time it shows, `None` while it stays.
    fn time(&self) -> Option<Duration> {
        match self.life {
            Life::ByKind => (self.kind != Kind::Error).then_some(LIFE),
            Life::Stay => None,
            Life::For(life) => Some(life),
        }
    }

    /// Has a ×: errors and keyed toasts.
    fn closable(&self) -> bool {
        self.kind == Kind::Error || self.key.is_some()
    }
}

struct Entry {
    id: u64,
    /// Raised each time a keyed toast is replaced.
    version: u64,
    toast: Toast,
    /// The time left before it leaves; `None` for one that stays.
    left: Option<Duration>,
}

/// The toasts of one window, oldest first, and their time.
#[derive(Default)]
struct ToastQueue {
    items: Vec<Entry>,
    next_id: u64,
}

impl ToastQueue {
    /// Adds a toast, or restarts the time of an equal one that is there.
    fn push(&mut self, toast: Toast) -> u64 {
        let left = toast.time();
        if let Some(entry) = self.items.iter_mut().find(|e| e.toast.same(&toast)) {
            entry.left = left;
            entry.toast = toast;
            entry.version += 1;
            return entry.id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Entry {
            id,
            version: 0,
            toast,
            left,
        });
        id
    }

    fn version(&self, id: u64) -> Option<u64> {
        self.items.iter().find(|e| e.id == id).map(|e| e.version)
    }

    fn dismiss(&mut self, id: u64) -> Option<Toast> {
        let at = self.items.iter().position(|e| e.id == id)?;
        Some(self.items.remove(at).toast)
    }

    /// The toasts on screen: the newest, the newest last.
    fn shown(&self) -> &[Entry] {
        &self.items[self.items.len().saturating_sub(SHOWN)..]
    }

    /// How many wait behind "+N more".
    fn hidden(&self) -> usize {
        self.items.len().saturating_sub(SHOWN)
    }

    /// Whether a toast on screen is counting down.
    fn counting(&self) -> bool {
        self.shown().iter().any(|e| e.left.is_some())
    }

    /// Takes `elapsed` from the toasts on screen, except the one under the
    /// pointer, and none while `paused` (a dialog is open). True when a
    /// toast left. One that takes a freed place starts its own time then.
    fn tick(&mut self, elapsed: Duration, hovered: Option<u64>, paused: bool) -> bool {
        if paused {
            return false;
        }
        let from = self.hidden();
        let before = self.items.len();
        let mut at = 0;
        self.items.retain_mut(|entry| {
            let on_screen = at >= from;
            at += 1;
            if !on_screen || hovered == Some(entry.id) {
                return true;
            }
            match &mut entry.left {
                Some(left) => {
                    *left = left.saturating_sub(elapsed);
                    !left.is_zero()
                }
                None => true,
            }
        });
        self.items.len() != before
    }
}

/// One window's stack of toasts.
pub struct Toasts {
    queue: ToastQueue,
    hovered: Option<u64>,
    /// The countdown task runs.
    ticking: bool,
}

impl Toasts {
    fn show(&mut self, toast: Toast, window: &mut Window, cx: &mut Context<Self>) {
        self.queue.push(toast);
        self.start_clock(window, cx);
        cx.notify();
    }

    /// Counts down while a toast on screen has time left, and stops then.
    fn start_clock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ticking || !self.queue.counting() {
            return;
        }
        self.ticking = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let running = this.update_in(cx, |this, window, cx| {
                    let paused = window.has_active_dialog(cx);
                    if this.queue.tick(TICK, this.hovered, paused) {
                        cx.notify();
                    }
                    this.ticking = this.queue.counting();
                    this.ticking
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn dismiss(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) -> Option<Toast> {
        let toast = self.queue.dismiss(id);
        if self.hovered == Some(id) {
            self.hovered = None;
        }
        // One that waited may have taken the place.
        self.start_clock(window, cx);
        cx.notify();
        toast
    }

    /// Runs the action or a choice of a keyed toast after this update, then
    /// closes the toast unless `handler` replaced it.
    fn run_keyed(
        &mut self,
        id: u64,
        version: u64,
        handler: Handler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.queue.version(id) != Some(version) {
            return;
        }
        let stack = cx.entity();
        window.defer(cx, move |window, cx| {
            handler(window, cx);
            stack.update(cx, |this, cx| {
                if this.queue.version(id) == Some(version) {
                    this.dismiss(id, window, cx);
                }
            });
        });
    }

    fn render_choice(
        &self,
        id: ElementId,
        entry: &Entry,
        choice: &Choice,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (toast, version) = (entry.id, entry.version);
        let handler = choice.handler.clone();
        let (fill, border, text) = match choice.primary {
            true => (theme::PRIMARY, theme::PRIMARY, theme::PANEL),
            false => (
                theme::ELEVATED,
                theme::BORDER_STRONG,
                theme::FOREGROUND_BRIGHT,
            ),
        };
        Button::new(id)
            .label(choice.label.clone())
            .cursor_pointer()
            .h(theme::room(theme::MCP_BUTTON_HEIGHT, theme::TEXT_TAB))
            .px(size(theme::SPACE_10))
            .rounded(size(theme::RADIUS_CHIP))
            .border_1()
            .border_color(color(border))
            .bg(color(fill))
            .text_color(color(text))
            .text_size(theme::text(theme::TEXT_TAB))
            .when(choice.primary, |b| b.font_weight(FontWeight::MEDIUM))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                // Under a dialog a toast can be read, not used.
                if !window.has_active_dialog(cx) {
                    this.run_keyed(toast, version, handler.clone(), window, cx);
                }
            }))
    }

    fn render_toast(&self, entry: &Entry, cx: &mut Context<Self>) -> AnyElement {
        let id = entry.id;
        let version = entry.version;
        let toast = &entry.toast;
        let base = toast
            .key
            .as_ref()
            .map_or_else(|| format!("toast-{id}"), |key| key.to_string());
        let name = |suffix: &str| ElementId::Name(format!("{base}{suffix}").into());
        let keyed = toast.key.is_some();
        div()
            .id(name(""))
            .flex()
            // The icon of a question is beside its first line.
            .map(|el| match toast.choices.is_empty() {
                true => el.items_center(),
                false => el.items_start(),
            })
            .gap(size(theme::SPACE_10))
            .min_h(size(theme::TOAST_MIN_HEIGHT))
            .px(size(theme::SPACE_12))
            .py(size(theme::SPACE_8))
            .rounded(size(theme::RADIUS_TOAST))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            // A click on a toast is the toast's, not what lies under it.
            .occlude()
            .on_hover(cx.listener(move |this, hovered: &bool, _, _| {
                if *hovered {
                    this.hovered = Some(id);
                } else if this.hovered == Some(id) {
                    this.hovered = None;
                }
            }))
            .child(codicon(toast.icon, theme::TOAST_ICON, toast.tint))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .when(!toast.wrap, |el| el.truncate())
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(toast.text.clone()),
                    )
                    .children(toast.detail.clone().map(|detail| {
                        div()
                            .when(!toast.wrap, |el| el.truncate())
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(detail)
                    }))
                    .when(!toast.choices.is_empty(), |el| {
                        let choices = toast.choices.iter().enumerate();
                        el.child(
                            div()
                                .mt(size(theme::SPACE_8))
                                .flex()
                                .flex_wrap()
                                .gap(size(theme::SPACE_8))
                                .children(choices.map(|(at, choice)| {
                                    let id = name(&format!("-choice-{at}"));
                                    self.render_choice(id, entry, choice, cx)
                                })),
                        )
                    }),
            )
            .children(toast.action.clone().map(|(label, handler)| {
                div()
                    .id(name("-action"))
                    .flex_shrink_0()
                    .cursor_pointer()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color(theme::PRIMARY))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        // Under a dialog a toast can be read, not used.
                        if window.has_active_dialog(cx) {
                            return;
                        }
                        if keyed {
                            // Its owner may replace it with what comes next;
                            // otherwise it closes.
                            this.run_keyed(id, version, handler.clone(), window, cx);
                            return;
                        }
                        let action = this.dismiss(id, window, cx).and_then(|toast| toast.action);
                        if let Some((_, handler)) = action {
                            handler(window, cx);
                        }
                    }))
                    .test_support()
            }))
            .when(toast.closable(), |el| {
                el.child(
                    div()
                        .id(name("-dismiss"))
                        .w(size(theme::SPACE_18))
                        .flex_shrink_0()
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .text_size(theme::text(theme::TEXT_TITLE))
                        .line_height(theme::text(theme::TEXT_TITLE))
                        .text_color(color(theme::MUTED))
                        .child("\u{d7}")
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            if window.has_active_dialog(cx) {
                                return;
                            }
                            let closed = this.dismiss(id, window, cx);
                            if let Some(handler) = closed.and_then(|t| t.on_dismiss) {
                                window.defer(cx, move |window, cx| handler(window, cx));
                            }
                        }))
                        .test_support(),
                )
            })
            .test_support()
            .into_any_element()
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hidden = self.queue.hidden();
        let toasts: Vec<AnyElement> = self
            .queue
            .shown()
            .iter()
            .map(|entry| self.render_toast(entry, cx))
            .collect();
        div()
            .id("toasts")
            .w(size(theme::TOAST_WIDTH))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .text_size(theme::text(theme::TEXT_BASE))
            .when(hidden > 0, |el| {
                el.child(
                    div()
                        .id("toasts-more")
                        .aria_label(format!("+{hidden} more"))
                        .flex()
                        .justify_end()
                        .px(size(theme::SPACE_12))
                        .text_size(theme::text(theme::TEXT_SM))
                        .text_color(color(theme::MUTED))
                        .child(format!("+{hidden} more"))
                        .test_support(),
                )
            })
            .children(toasts)
            .test_support()
    }
}

/// Each window's stack.
#[derive(Default)]
struct Stacks(HashMap<WindowId, Entity<Toasts>>);

impl Global for Stacks {}

/// The stack of `window`, made on first use.
pub(crate) fn stack(window: &Window, cx: &mut App) -> Entity<Toasts> {
    let id = window.window_handle().window_id();
    if let Some(stack) = cx.default_global::<Stacks>().0.get(&id) {
        return stack.clone();
    }
    let stack = cx.new(|_| Toasts {
        queue: ToastQueue::default(),
        hovered: None,
        ticking: false,
    });
    // Windows closed since the last one was made take their stacks along.
    let open: Vec<WindowId> = cx.windows().iter().map(|w| w.window_id()).collect();
    let stacks = &mut cx.default_global::<Stacks>().0;
    stacks.retain(|window, _| open.contains(window));
    stacks.insert(id, stack.clone());
    stack
}

/// Shows `toast` in `window`.
pub fn show(toast: Toast, window: &mut Window, cx: &mut App) {
    stack(window, cx).update(cx, |stack, cx| stack.show(toast, window, cx));
}

/// Closes the toast of `window` with this key, if it is there, without
/// running what its × runs.
pub(crate) fn close(key: &str, window: &mut Window, cx: &mut App) {
    stack(window, cx).update(cx, |stack, cx| {
        let entry = (stack.queue.items.iter()).find(|e| e.toast.key.as_deref() == Some(key));
        if let Some(id) = entry.map(|e| e.id) {
            stack.dismiss(id, window, cx);
        }
    });
}

/// The labels of the choices of the toast shown last.
#[cfg(test)]
pub(crate) fn choices(window: &Window, cx: &mut App) -> Vec<String> {
    let stack = stack(window, cx);
    let items = &stack.read(cx).queue.items;
    let choices = items.last().map(|e| e.toast.choices.iter());
    (choices.into_iter().flatten())
        .map(|c| c.label.to_string())
        .collect()
}

/// The first lines of the window's toasts, oldest first.
#[cfg(test)]
pub(crate) fn texts(window: &Window, cx: &mut App) -> Vec<String> {
    let stack = stack(window, cx);
    stack
        .read(cx)
        .queue
        .items
        .iter()
        .map(|e| e.toast.text.to_string())
        .collect()
}

/// The details and action labels of the window's toasts, oldest first.
#[cfg(test)]
pub(crate) fn extras(window: &Window, cx: &mut App) -> Vec<(Option<String>, Option<String>)> {
    let stack = stack(window, cx);
    stack
        .read(cx)
        .queue
        .items
        .iter()
        .map(|e| {
            (
                e.toast.detail.as_ref().map(|d| d.to_string()),
                e.toast.action.as_ref().map(|(l, _)| l.to_string()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn texts(queue: &ToastQueue) -> Vec<&str> {
        queue
            .shown()
            .iter()
            .map(|e| e.toast.text.as_ref())
            .collect()
    }

    #[test]
    fn a_keyed_toast_is_replaced_in_place() {
        let mut queue = ToastQueue::default();
        let first = queue.push(Toast::note("Offer").key("lsp-offer-x").stay());
        queue.push(Toast::done("Other"));
        let again = queue.push(Toast::note("Installing\u{2026}").key("lsp-offer-x").stay());
        assert_eq!(first, again);
        assert_eq!(texts(&queue), ["Installing\u{2026}", "Other"]);
        assert_eq!(queue.version(first), Some(1));
        // A staying toast never leaves on its own.
        queue.tick(60 * SECOND, None, false);
        assert_eq!(texts(&queue), ["Installing\u{2026}"]);
    }

    #[test]
    fn a_toast_can_have_its_own_time() {
        let mut queue = ToastQueue::default();
        queue.push(Toast::done("Installed").life(3 * SECOND));
        assert!(!queue.tick(2 * SECOND, None, false));
        assert!(queue.tick(SECOND, None, false));
        assert!(queue.shown().is_empty());
    }

    #[test]
    fn a_toast_leaves_after_five_seconds_on_screen() {
        let mut queue = ToastQueue::default();
        queue.push(Toast::done("Discarded 1 file"));
        assert!(!queue.tick(4 * SECOND, None, false));
        assert_eq!(texts(&queue), ["Discarded 1 file"]);
        assert!(queue.tick(SECOND, None, false));
        assert!(queue.shown().is_empty());
        assert!(!queue.counting());
    }

    #[test]
    fn time_stops_under_the_pointer_and_under_a_dialog() {
        let mut queue = ToastQueue::default();
        let id = queue.push(Toast::done("Discarded 1 file"));
        queue.tick(10 * SECOND, Some(id), false);
        queue.tick(10 * SECOND, None, true);
        assert_eq!(texts(&queue), ["Discarded 1 file"]);
        // What was left before is what is left after.
        queue.tick(4 * SECOND, None, false);
        assert_eq!(queue.shown().len(), 1);
        queue.tick(SECOND, None, false);
        assert!(queue.shown().is_empty());
    }

    #[test]
    fn an_error_stays_until_dismissed() {
        let mut queue = ToastQueue::default();
        let id = queue.push(Toast::error("Push failed").detail("remote rejected"));
        assert!(!queue.counting());
        assert!(!queue.tick(60 * SECOND, None, false));
        assert_eq!(texts(&queue), ["Push failed"]);
        assert!(queue.dismiss(id).is_some());
        assert!(queue.shown().is_empty());
    }

    #[test]
    fn a_fourth_toast_waits_and_its_time_starts_when_it_shows() {
        let mut queue = ToastQueue::default();
        queue.push(Toast::done("one"));
        queue.tick(3 * SECOND, None, false);
        for text in ["two", "three", "four"] {
            queue.push(Toast::done(text));
        }
        assert_eq!(texts(&queue), ["two", "three", "four"]);
        assert_eq!(queue.hidden(), 1);
        // "one" does not count while it waits; the three on screen leave.
        assert!(queue.tick(5 * SECOND, None, false));
        assert_eq!(queue.hidden(), 0);
        assert_eq!(texts(&queue), ["one"]);
        // It had two seconds left when it was pushed off the screen.
        queue.tick(SECOND, None, false);
        assert_eq!(texts(&queue), ["one"]);
        queue.tick(SECOND, None, false);
        assert!(queue.shown().is_empty());
    }

    #[test]
    fn dismissing_one_brings_the_newest_that_waited() {
        let mut queue = ToastQueue::default();
        let ids: Vec<u64> = ["one", "two", "three", "four"]
            .into_iter()
            .map(|text| queue.push(Toast::error(text)))
            .collect();
        assert_eq!(queue.hidden(), 1);
        queue.dismiss(ids[2]);
        assert_eq!(texts(&queue), ["one", "two", "four"]);
        assert_eq!(queue.hidden(), 0);
    }

    #[test]
    fn the_same_toast_again_restarts_its_time_and_adds_nothing() {
        let mut queue = ToastQueue::default();
        let first = queue.push(Toast::done("Copied"));
        queue.tick(4 * SECOND, None, false);
        assert_eq!(queue.push(Toast::done("Copied")), first);
        assert_eq!(queue.shown().len(), 1);
        queue.tick(4 * SECOND, None, false);
        assert_eq!(texts(&queue), ["Copied"]);
        // A different second line is a different toast.
        queue.push(Toast::done("Copied").detail("path"));
        assert_eq!(queue.shown().len(), 2);
    }

    mod window {
        use std::cell::Cell;

        use gpui_kit::base::Root;
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{TestAppContext, WindowHandle};

        use super::super::*;
        use crate::git_panel::tests::{click, present, with};

        fn open(cx: &mut TestAppContext) -> WindowHandle<Root> {
            crate::tests::open(cx, 1440., 900.).0
        }

        fn toast(cx: &mut TestAppContext, window: WindowHandle<Root>, toast: Toast) {
            with(cx, window, |w, cx| show(toast, w, cx));
            cx.run_until_parked();
        }

        /// Lets `tenths` tenths of a second pass, a tick at a time.
        fn pass(cx: &mut TestAppContext, tenths: u32) {
            for _ in 0..tenths {
                cx.executor().advance_clock(TICK);
                cx.run_until_parked();
            }
        }

        fn shown(cx: &mut TestAppContext, window: WindowHandle<Root>) -> Vec<String> {
            with(cx, window, |w, cx| texts(w, cx))
        }

        #[gpui_kit::test]
        fn a_toast_leaves_after_five_seconds_but_not_under_the_pointer(cx: &mut TestAppContext) {
            let window = open(cx);
            toast(cx, window, Toast::done("Discarded 1 file"));
            assert!(present(cx, window, "toast-0"));
            pass(cx, 48);
            assert!(present(cx, window, "toast-0"));
            pass(cx, 3);
            assert!(!present(cx, window, "toast-0"));

            toast(cx, window, Toast::done("Discarded 1 file"));
            with(cx, window, |w, cx| w.hover("toast-1", cx));
            pass(cx, 80);
            assert!(present(cx, window, "toast-1"), "kept while hovered");
            with(cx, window, |w, cx| w.hover("status-bar", cx));
            pass(cx, 48);
            assert!(present(cx, window, "toast-1"));
            pass(cx, 3);
            assert!(!present(cx, window, "toast-1"));
        }

        #[gpui_kit::test]
        fn an_error_stays_until_its_cross_is_pressed(cx: &mut TestAppContext) {
            let window = open(cx);
            toast(
                cx,
                window,
                Toast::error("Push failed").detail("agent/refund \u{b7} remote rejected"),
            );
            pass(cx, 300);
            assert!(present(cx, window, "toast-0"));
            click(cx, window, "toast-0-dismiss");
            assert!(!present(cx, window, "toast-0"));
        }

        #[gpui_kit::test]
        fn a_fourth_toast_collapses_the_oldest_into_one_more(cx: &mut TestAppContext) {
            let window = open(cx);
            for text in ["one", "two", "three", "four"] {
                toast(cx, window, Toast::error(text));
            }
            assert!(!present(cx, window, "toast-0"));
            for id in ["toast-1", "toast-2", "toast-3", "toasts-more"] {
                assert!(present(cx, window, id), "{id}");
            }
            let more = crate::git_panel::tests::label(cx, window, "toasts-more");
            assert_eq!(more, "+1 more");
            // A place frees: the one that waited shows.
            click(cx, window, "toast-2-dismiss");
            assert!(present(cx, window, "toast-0"));
            assert!(!present(cx, window, "toasts-more"));
            // The same message again is the same toast.
            toast(cx, window, Toast::error("four"));
            assert_eq!(shown(cx, window), ["one", "two", "four"]);
        }

        #[gpui_kit::test]
        fn the_action_runs_once_and_closes_the_toast(cx: &mut TestAppContext) {
            let window = open(cx);
            let runs = Rc::new(Cell::new(0));
            let seen = runs.clone();
            toast(
                cx,
                window,
                Toast::done("Discarded 1 file")
                    .action("Undo", Rc::new(move |_, _| seen.set(seen.get() + 1))),
            );
            click(cx, window, "toast-0-action");
            assert_eq!(runs.get(), 1);
            assert!(!present(cx, window, "toast-0"));
        }

        #[gpui_kit::test]
        fn a_keyed_toast_is_replaced_by_its_action_and_its_cross_runs_its_handler(
            cx: &mut TestAppContext,
        ) {
            let window = open(cx);
            let closed = Rc::new(Cell::new(0));
            let seen = closed.clone();
            let next: Handler = Rc::new(|window, cx| {
                show(
                    Toast::note("Installing\u{2026}").key("offer").stay(),
                    window,
                    cx,
                )
            });
            toast(
                cx,
                window,
                Toast::note("Install it?")
                    .key("offer")
                    .stay()
                    .action("Install", next)
                    .on_dismiss(Rc::new(move |_, _| seen.set(seen.get() + 1))),
            );
            pass(cx, 100);
            assert!(present(cx, window, "offer"), "stays");
            click(cx, window, "offer-action");
            assert_eq!(shown(cx, window), ["Installing\u{2026}"]);
            assert!(present(cx, window, "offer"), "replaced, not closed");
            assert!(!present(cx, window, "offer-action"));
            click(cx, window, "offer-dismiss");
            assert!(!present(cx, window, "offer"));
            assert_eq!(closed.get(), 0, "the replacement has no handler");

            toast(
                cx,
                window,
                Toast::note("Install it?")
                    .key("offer")
                    .stay()
                    .on_dismiss(Rc::new({
                        let seen = closed.clone();
                        move |_, _| seen.set(seen.get() + 1)
                    })),
            );
            click(cx, window, "offer-dismiss");
            assert_eq!(closed.get(), 1);
        }

        #[gpui_kit::test]
        fn a_question_is_answered_by_one_of_its_choices(cx: &mut TestAppContext) {
            let window = open(cx);
            let ran: Rc<std::cell::RefCell<Vec<&str>>> = Rc::default();
            let note = |what: &'static str| -> Handler {
                let ran = ran.clone();
                Rc::new(move |_, _| ran.borrow_mut().push(what))
            };
            let question = || {
                Toast::note("Format on save?")
                    .key("offer")
                    .stay()
                    .choice("Prettier", true, note("yes"))
                    .choice("Not in This Project", false, note("no"))
                    .on_dismiss(note("closed"))
            };
            let focus = |cx: &mut TestAppContext| with(cx, window, |w, cx| w.focused(cx));
            let before = focus(cx);
            toast(cx, window, question());
            assert_eq!(focus(cx), before, "it takes no focus");
            assert_eq!(
                with(cx, window, |w, cx| choices(w, cx)),
                ["Prettier", "Not in This Project"]
            );
            click(cx, window, "offer-choice-1");
            assert_eq!(*ran.borrow(), ["no"]);
            assert!(!present(cx, window, "offer"));
            assert_eq!(focus(cx), before);

            toast(cx, window, question());
            click(cx, window, "offer-dismiss");
            assert_eq!(*ran.borrow(), ["no", "closed"]);

            // By keyboard, in order.
            toast(cx, window, question());
            let on = |cx: &mut TestAppContext, id: &'static str| {
                with(cx, window, |w, _| w.find(id).focused() == Some(true))
            };
            for _ in 0..100 {
                if on(cx, "offer-choice-0") {
                    break;
                }
                with(cx, window, |w, cx| w.press("tab", cx));
            }
            assert!(on(cx, "offer-choice-0"));
            with(cx, window, |w, cx| w.press("tab", cx));
            assert!(on(cx, "offer-choice-1"));
            with(cx, window, |w, cx| w.press("enter", cx));
            cx.run_until_parked();
            assert_eq!(*ran.borrow(), ["no", "closed", "no"]);

            // Closed by its owner: no handler runs.
            toast(cx, window, question());
            with(cx, window, |w, cx| close("offer", w, cx));
            cx.run_until_parked();
            assert!(!present(cx, window, "offer"));
            assert_eq!(ran.borrow().len(), 3);
        }

        #[gpui_kit::test]
        fn a_keyed_action_that_shows_nothing_closes_its_toast(cx: &mut TestAppContext) {
            let window = open(cx);
            toast(
                cx,
                window,
                Toast::done("Installed")
                    .key("offer")
                    .stay()
                    .action("Start", Rc::new(|_, _| {})),
            );
            click(cx, window, "offer-action");
            assert!(!present(cx, window, "offer"));
        }

        #[gpui_kit::test]
        fn a_three_second_toast_leaves_after_three_seconds(cx: &mut TestAppContext) {
            let window = open(cx);
            toast(
                cx,
                window,
                Toast::done("Installed")
                    .key("offer")
                    .life(Duration::from_secs(3)),
            );
            pass(cx, 28);
            assert!(present(cx, window, "offer"));
            pass(cx, 3);
            assert!(!present(cx, window, "offer"));
        }

        #[gpui_kit::test]
        fn under_a_dialog_a_toast_keeps_its_time_and_takes_no_clicks(cx: &mut TestAppContext) {
            let window = open(cx);
            let runs = Rc::new(Cell::new(0));
            let seen = runs.clone();
            toast(
                cx,
                window,
                Toast::event(Codicon::Check, "Fix flaky cart test finished")
                    .action("Open", Rc::new(move |_, _| seen.set(seen.get() + 1))),
            );
            with(cx, window, crate::dialog::about);
            cx.run_until_parked();
            pass(cx, 80);
            assert!(present(cx, window, "toast-0"), "readable over the dialog");
            click(cx, window, "toast-0-action");
            assert_eq!(runs.get(), 0);
            assert!(present(cx, window, "toast-0"));
            // Its five seconds start when the dialog closes.
            click(cx, window, "dialog-confirm");
            pass(cx, 48);
            assert!(present(cx, window, "toast-0"));
            pass(cx, 3);
            assert!(!present(cx, window, "toast-0"));
        }
    }
}
