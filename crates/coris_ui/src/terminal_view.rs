//! One terminal on screen: the pane that owns a `coris_terminal::Terminal`,
//! and the element that draws its grid (`specs/020-terminal`, research R5).

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use coris_terminal::{
    Key, Mods, MouseButton as TermButton, MouseInput, MouseKind, Point as CellPoint, Rgb,
    SelectKind, SpawnCommand, Terminal, TerminalError, TerminalSize,
};
use futures::StreamExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClickEvent, ClipboardItem, Context, Element,
    ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle, Font, FontFeatures,
    FontStyle, FontWeight, GlobalElementId, Hsla, InspectorElementId, InteractiveElement as _,
    IntoElement, KeyBinding, KeyDownEvent, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Render, ScrollEvent, SharedString, Size,
    StatefulInteractiveElement as _, StrikethroughStyle, Style, Styled as _, TestSupportExt as _,
    TextRun, UTF16Selection, UnderlineStyle, Window, actions, anchored, deferred, div, fill,
    outline, point, px, relative, size as gsize,
};

use crate::theme::{self, color, size};
use crate::widgets::Fonts;

/// The key context of the grid.
pub const CONTEXT: &str = "Terminal";

actions!(
    terminal,
    [
        Copy,
        Paste,
        Clear,
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom
    ]
);

#[cfg(target_os = "macos")]
const COPY_KEY: &str = "cmd-c";
#[cfg(target_os = "macos")]
const PASTE_KEY: &str = "cmd-v";
#[cfg(target_os = "macos")]
pub(crate) const CLEAR_KEY: &str = "cmd-k";
#[cfg(not(target_os = "macos"))]
const COPY_KEY: &str = "ctrl-shift-c";
#[cfg(not(target_os = "macos"))]
const PASTE_KEY: &str = "ctrl-shift-v";
/// Taken from the shell's kill-line (`067`); a full-screen program keeps it.
#[cfg(not(target_os = "macos"))]
pub(crate) const CLEAR_KEY: &str = "ctrl-k";

/// Scroll by page and to the ends, as in VS Code: PageUp, PageDown, ⌘Home
/// and ⌘End on macOS, with Shift on Linux.
#[cfg(target_os = "macos")]
pub(crate) const SCROLL_KEYS: [&str; 4] = ["pageup", "pagedown", "cmd-home", "cmd-end"];
#[cfg(not(target_os = "macos"))]
pub(crate) const SCROLL_KEYS: [&str; 4] =
    ["shift-pageup", "shift-pagedown", "shift-home", "shift-end"];

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(COPY_KEY, Copy, Some(CONTEXT)),
        KeyBinding::new(PASTE_KEY, Paste, Some(CONTEXT)),
        KeyBinding::new(CLEAR_KEY, Clear, Some(CONTEXT)),
        KeyBinding::new(SCROLL_KEYS[0], ScrollPageUp, Some(CONTEXT)),
        KeyBinding::new(SCROLL_KEYS[1], ScrollPageDown, Some(CONTEXT)),
        KeyBinding::new(SCROLL_KEYS[2], ScrollToTop, Some(CONTEXT)),
        KeyBinding::new(SCROLL_KEYS[3], ScrollToBottom, Some(CONTEXT)),
    ]);
}

/// How long a repaint waits for the rest of a burst of output.
const COALESCE: std::time::Duration = std::time::Duration::from_millis(4);
/// How long composed text stays drawn while its echo is awaited.
const HOLD: std::time::Duration = std::time::Duration::from_millis(80);

/// Starts terminals; tests swap it for one that runs `cat`.
pub type Factory = Rc<
    dyn Fn(
        SpawnCommand,
        TerminalSize,
        coris_terminal::Palette,
        Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Terminal, TerminalError>,
>;

#[cfg_attr(test, allow(dead_code))]
pub fn real_factory() -> Factory {
    Rc::new(Terminal::spawn)
}

/// Window tests run `cat` instead of the user's shell: it echoes what it is
/// sent, whatever the machine has installed.
#[cfg(test)]
pub fn cat_factory() -> Factory {
    program_factory("cat", &[])
}

#[cfg(test)]
pub fn program_factory(program: &'static str, args: &'static [&'static str]) -> Factory {
    Rc::new(move |mut command, size, palette, notify| {
        command.program = Some(program.into());
        command.args = args.iter().map(|a| a.to_string()).collect();
        Terminal::spawn(command, size, palette, notify)
    })
}

pub struct TerminalPane {
    pub(crate) terminal: Terminal,
    pub(crate) focus: FocusHandle,
    /// Composition in progress (input methods), drawn at the cursor.
    marked: Option<String>,
    /// Composed text just handed to the program, kept on screen until the
    /// program's echo arrives so it does not vanish for a frame.
    committed: Option<String>,
    /// Where the grid is in the window and how big one cell is, set when drawn.
    pub(crate) grid: Bounds<Pixels>,
    cell: Size<Pixels>,
    scroll_remainder: f32,
    selecting: bool,
    /// The button a program is being sent drags for.
    reporting: Option<TermButton>,
    /// `terminal.font_size`, in pixels; the cells follow it.
    font_size: f32,
    /// How the task run here ended (`033` US2.7).
    pub(crate) task_end: Option<String>,
    /// Where the right-click menu is open (`067`).
    menu: Option<gpui_kit::Point<Pixels>>,
}

impl TerminalPane {
    pub fn start(
        factory: &Factory,
        command: SpawnCommand,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>, TerminalError> {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = tx.unbounded_send(());
        });
        let terminal = factory(
            command,
            TerminalSize::default(),
            theme::terminal_palette(),
            notify,
        )?;
        let pane = cx.new(|cx| Self::new(terminal, window, cx));
        // One repaint for a whole burst of output.
        pane.update(cx, |_, cx| {
            cx.spawn(async move |this, cx| {
                while rx.next().await.is_some() {
                    // Wait a moment so the pieces of one change (a backspace
                    // and its replacement, a prompt redrawn in two reads)
                    // land in one frame instead of showing half done.
                    cx.background_executor().timer(COALESCE).await;
                    while rx.try_recv().is_ok() {}
                    let alive = this.update(cx, |this, cx| {
                        this.committed = None;
                        // A program may put text on the clipboard (OSC 52).
                        if let Some(text) = this.terminal.take_clipboard() {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        }
                        cx.notify();
                    });
                    if alive.is_err() {
                        break;
                    }
                }
            })
            .detach();
        });
        Ok(pane)
    }

    fn new(terminal: Terminal, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        cx.on_focus_in(&focus, window, |this, _, cx| {
            this.terminal.focus_changed(true);
            cx.notify();
        })
        .detach();
        cx.on_focus_out(&focus, window, |this, _, _, cx| {
            this.terminal.focus_changed(false);
            cx.notify();
        })
        .detach();
        Self {
            terminal,
            focus,
            marked: None,
            committed: None,
            grid: Bounds::default(),
            cell: gsize(px(8.), px(theme::LINE_HEIGHT_CODE)),
            scroll_remainder: 0.,
            selecting: false,
            reporting: None,
            font_size: theme::TEXT_BASE,
            task_end: None,
            menu: None,
        }
    }

    /// Draws the grid at `px`; the next frame resizes the program's
    /// terminal to the cells that fit.
    pub(crate) fn set_font_size(&mut self, px: f32, cx: &mut Context<Self>) {
        if self.font_size != px {
            self.font_size = px;
            cx.notify();
        }
    }

    pub fn focus_pane(pane: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let handle = pane.read(cx).focus.clone();
        window.focus(&handle, cx);
    }

    fn cell_at(&self, position: gpui_kit::Point<Pixels>) -> CellPoint {
        let rel = position - self.grid.origin;
        let col = (rel.x / self.cell.width).floor().max(0.) as i64;
        let row = (rel.y / self.cell.height).floor() as i64;
        let size = self.terminal.size();
        CellPoint {
            row: row.clamp(0, i64::from(size.rows) - 1) as i32,
            col: col.clamp(0, i64::from(size.cols) - 1) as u16,
        }
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.terminal.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.terminal.paste(&text);
            cx.notify();
        }
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        if self.in_alt_screen(cx) {
            return;
        }
        self.terminal.clear();
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    /// The right-click menu at the pointer.
    fn render_menu(&self, at: gpui_kit::Point<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        type Run = fn(&mut TerminalPane, &mut Context<TerminalPane>);
        let can_copy = self.terminal.selected_text().is_some_and(|t| !t.is_empty());
        let items: [(&str, &str, &str, bool, Run); 3] = [
            ("terminal-menu-copy", "Copy", COPY_KEY, can_copy, Self::copy),
            ("terminal-menu-paste", "Paste", PASTE_KEY, true, Self::paste),
            ("terminal-menu-clear", "Clear", CLEAR_KEY, true, Self::clear),
        ];
        let list = div()
            .id("terminal-menu")
            .w(size(theme::MENU_WIDTH))
            .py(size(theme::MENU_PADDING))
            .flex()
            .flex_col()
            .rounded(size(theme::RADIUS_POPOVER))
            .border_1()
            .border_color(color(theme::BORDER_STRONG))
            .bg(color(theme::ELEVATED))
            .shadow_lg()
            .occlude()
            .font_family(cx.global::<Fonts>().ui.clone())
            .text_size(size(theme::TEXT_BASE))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)))
            .children(items.map(|(id, label, key, enabled, run)| {
                let row = crate::graph_view::menu_item(id.into(), label.into(), false)
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(size(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(coris_workspace::palette::binding_label(key)),
                    );
                if enabled {
                    row.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.close_menu(cx);
                        run(this, cx);
                    }))
                } else {
                    row.opacity(theme::DISABLED_OPACITY).cursor_default()
                }
                .test_support()
            }))
            .test_support();
        deferred(anchored().position(at).child(list)).into_any_element()
    }

    /// A full-screen program (`less`, `vim`) has no history to scroll: the
    /// scroll keys reach it instead, as VS Code does outside the normal
    /// buffer.
    fn in_alt_screen(&self, cx: &mut Context<Self>) -> bool {
        let alt = self.terminal.modes().alt_screen;
        if alt {
            cx.propagate();
        }
        alt
    }

    fn scroll_by(&mut self, page: i32, cx: &mut Context<Self>) {
        if self.in_alt_screen(cx) {
            return;
        }
        self.terminal
            .scroll(page * i32::from(self.terminal.size().rows));
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        if self.menu.is_some() && k.key == "escape" {
            self.close_menu(cx);
            cx.stop_propagation();
            return;
        }
        let m = &k.modifiers;
        if m.platform {
            return;
        }
        let meta = m.alt && !cfg!(target_os = "macos");
        // Plain typing goes through the input handler, which also serves input
        // methods; everything else is encoded here.
        if is_typed(k, meta) {
            return;
        }
        let Some(key) = key_from(&k.key, k.key_char.as_deref()) else {
            return;
        };
        let mods = Mods {
            shift: m.shift,
            ctrl: m.control,
            alt: m.alt,
        };
        let scrolled = self.terminal.scrolled_back();
        self.terminal.key(key, mods);
        cx.stop_propagation();
        // The program's echo repaints; only leaving the history needs this.
        if scrolled {
            cx.notify();
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let at = self.cell_at(event.position);
        let mods = mods_of(&event.modifiers);
        if !mods.shift {
            let button = button_of(event.button);
            let sent = self.terminal.mouse(MouseInput {
                kind: MouseKind::Press,
                button,
                at,
                mods,
            });
            if sent {
                self.reporting = Some(button);
                return;
            }
        }
        if event.button == MouseButton::Right {
            self.menu = Some(event.position);
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        let kind = match event.click_count {
            0 | 1 => SelectKind::Simple,
            2 => SelectKind::Word,
            _ => SelectKind::Line,
        };
        self.terminal.select_start(at, kind);
        self.selecting = true;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = self.cell_at(event.position);
        let mods = mods_of(&event.modifiers);
        if let Some(button) = self.reporting {
            self.terminal.mouse(MouseInput {
                kind: MouseKind::Move,
                button,
                at,
                mods,
            });
        } else if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            self.terminal.select_update(at);
            cx.notify();
        } else if event.pressed_button.is_none() && !mods.shift {
            self.terminal.mouse(MouseInput {
                kind: MouseKind::Move,
                button: TermButton::None,
                at,
                mods,
            });
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let at = self.cell_at(event.position);
        if let Some(button) = self.reporting.take() {
            self.terminal.mouse(MouseInput {
                kind: MouseKind::Release,
                button,
                at,
                mods: mods_of(&event.modifiers),
            });
        }
        self.selecting = false;
        cx.notify();
    }

    fn scroll_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(self.cell.height).y;
        self.scroll_remainder += delta / self.cell.height;
        let lines = self.scroll_remainder.trunc() as i32;
        if lines == 0 {
            return;
        }
        self.scroll_remainder -= lines as f32;
        let mods = mods_of(&event.modifiers);
        let modes = self.terminal.modes();
        let at = self.cell_at(event.position);
        let button = if lines > 0 {
            TermButton::WheelUp
        } else {
            TermButton::WheelDown
        };
        if !mods.shift && modes.mouse != coris_terminal::MouseMode::Off {
            for _ in 0..lines.unsigned_abs() {
                self.terminal.mouse(MouseInput {
                    kind: MouseKind::Press,
                    button,
                    at,
                    mods,
                });
            }
        } else if modes.alt_screen && modes.alternate_scroll {
            let key = if lines > 0 { Key::Up } else { Key::Down };
            for _ in 0..lines.unsigned_abs() {
                self.terminal.key(key, Mods::default());
            }
        } else {
            self.terminal.scroll(lines * 3);
        }
        cx.notify();
    }

    /// The line under the grid when the program has ended abnormally, or
    /// when a task has ended, however it did.
    pub(crate) fn exit_line(&self) -> Option<String> {
        if let Some(line) = &self.task_end {
            return Some(line.clone());
        }
        match self.terminal.exit()? {
            coris_terminal::ExitState::Code(0) => None,
            coris_terminal::ExitState::Code(n) => Some(format!("Process exited with code {n}")),
            coris_terminal::ExitState::Signal(s) => Some(format!("Process exited with signal {s}")),
        }
    }
}

fn mods_of(m: &gpui_kit::Modifiers) -> Mods {
    Mods {
        shift: m.shift,
        ctrl: m.control,
        alt: m.alt,
    }
}

fn button_of(b: MouseButton) -> TermButton {
    match b {
        MouseButton::Left => TermButton::Left,
        MouseButton::Middle => TermButton::Middle,
        _ => TermButton::Right,
    }
}

/// GPUI's key name to ours. `typed` is the character the key would type.
/// Whether the keystroke is text for the input handler. Enter, Tab and Escape
/// carry a control character as their `key_char` (a real keyboard sets it) but
/// are keys the program must receive, so they are not text.
fn is_typed(k: &gpui_kit::Keystroke, meta: bool) -> bool {
    let Some(text) = k.key_char.as_deref() else {
        return false;
    };
    !k.modifiers.control && !meta && text.chars().all(|c| !c.is_control())
}

pub(crate) fn key_from(name: &str, typed: Option<&str>) -> Option<Key> {
    Some(match name {
        "enter" => Key::Enter,
        "backspace" => Key::Backspace,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        "insert" => Key::Insert,
        "delete" => Key::Delete,
        "space" => Key::Char(' '),
        f if f.len() >= 2 && f.starts_with('f') && f[1..].chars().all(|c| c.is_ascii_digit()) => {
            Key::F(f[1..].parse().ok()?)
        }
        other => {
            let mut chars = other.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                // A name we do not know (volume keys and the like).
                let mut t = typed?.chars();
                let c = t.next()?;
                return t.next().is_none().then_some(Key::Char(c));
            }
            Key::Char(c)
        }
    })
}

impl Render for TerminalPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pane = cx.entity();
        let mut body = div()
            .id("terminal-grid")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key_down(e, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste(cx)))
            .on_action(cx.listener(|this, _: &Clear, _, cx| this.clear(cx)))
            .on_action(cx.listener(|this, _: &ScrollPageUp, _, cx| this.scroll_by(1, cx)))
            .on_action(cx.listener(|this, _: &ScrollPageDown, _, cx| this.scroll_by(-1, cx)))
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| {
                if this.in_alt_screen(cx) {
                    return;
                }
                this.terminal.scroll_to_top();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ScrollToBottom, _, cx| {
                if this.in_alt_screen(cx) {
                    return;
                }
                this.terminal.scroll_to_bottom();
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e, window, cx| this.mouse_down(e, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, e, window, cx| this.mouse_down(e, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e, window, cx| this.mouse_down(e, window, cx)),
            )
            .on_mouse_move(cx.listener(|this, e, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, e, _, cx| this.mouse_up(e, cx)),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, e, _, cx| this.mouse_up(e, cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, e, _, cx| this.mouse_up(e, cx)),
            )
            .on_scroll(cx.listener(|this, e, _, cx| this.scroll_wheel(e, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(GridElement { pane: pane.clone() }),
            )
            .children(self.menu.map(|at| self.render_menu(at, cx)));
        if let Some(line) = self.exit_line() {
            body = body.child(
                div()
                    .id("terminal-exit")
                    .flex_shrink_0()
                    .text_color(color(theme::MUTED))
                    .child(line)
                    .test_support(),
            );
        }
        body.test_support()
    }
}

impl EntityInputHandler for TerminalPane {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|m| 0..m.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.committed = self.marked.take();
        self.terminal.text(text);
        if self.committed.is_some() {
            // Normally the echo clears it; this is for a program that never
            // echoes.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOLD).await;
                let _ = this.update(cx, |this, cx| {
                    if this.committed.take().is_some() {
                        cx.notify();
                    }
                });
            })
            .detach();
        } else if self.terminal.scrolled_back() {
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.marked = (!new_text.is_empty()).then(|| new_text.to_owned());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The input method's candidate window sits at the cursor cell.
        let cursor = self.terminal.screen().cursor?;
        Some(Bounds {
            origin: element_bounds.origin
                + point(
                    self.cell.width * f32::from(cursor.col),
                    self.cell.height * f32::from(cursor.row),
                ),
            size: self.cell,
        })
    }

    fn character_index_for_point(
        &mut self,
        _: gpui_kit::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// Draws the grid of one terminal.
struct GridElement {
    pane: Entity<TerminalPane>,
}

struct Prepaint {
    screen: coris_terminal::Screen,
    cell: Size<Pixels>,
    font: Font,
    focused: bool,
    marked: Option<String>,
}

fn hsla(c: Rgb) -> Hsla {
    gpui_kit::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)).into()
}

impl Element for GridElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let font = Font {
            family: Fonts::mono(cx),
            features: FontFeatures::disable_ligatures(),
            fallbacks: icon_fallbacks(cx),
            ..Font::default()
        };
        let font_size = size(self.pane.read(cx).font_size);
        let font_id = cx.text_system().resolve_font(&font);
        let cell_width = cx
            .text_system()
            .advance(font_id, font_size, 'm')
            .map(|s| s.width)
            .unwrap_or(px(8.));
        // Rows keep the design's 13/21 proportion at any size.
        let line_height =
            (f32::from(font_size) * theme::LINE_HEIGHT_CODE / theme::TEXT_BASE).round();
        let cell = gsize(cell_width, size(line_height));
        let cols = (bounds.size.width / cell.width).floor().max(1.) as u16;
        let rows = (bounds.size.height / cell.height).floor().max(1.) as u16;
        let focused = self.pane.read(cx).focus.is_focused(window);
        self.pane.update(cx, |pane, _| {
            pane.grid = bounds;
            pane.cell = cell;
            pane.terminal.resize(TerminalSize {
                rows,
                cols,
                cell_width: f32::from(cell.width).round() as u16,
                cell_height: f32::from(cell.height).round() as u16,
            });
        });
        let pane = self.pane.read(cx);
        Prepaint {
            screen: pane.terminal.screen(),
            cell,
            font,
            focused,
            marked: pane.marked.clone().or_else(|| pane.committed.clone()),
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        pre: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.pane.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.pane.clone()),
            cx,
        );

        let palette = theme::terminal_palette();
        let default_bg = palette.background;
        let font_size = size(self.pane.read(cx).font_size);
        let cell = pre.cell;
        let at = |row: usize, col: usize| {
            bounds.origin + point(cell.width * col as f32, cell.height * row as f32)
        };

        // Backgrounds, in runs of one colour.
        for (row, cells) in pre.screen.rows.iter().enumerate() {
            let mut col = 0;
            while col < cells.len() {
                let bg = cells[col].bg;
                let start = col;
                while col < cells.len() && cells[col].bg == bg {
                    col += 1;
                }
                if bg != default_bg {
                    window.paint_quad(fill(
                        Bounds::new(
                            at(row, start),
                            gsize(cell.width * (col - start) as f32, cell.height),
                        ),
                        hsla(bg),
                    ));
                }
            }
        }

        // Selection, over the backgrounds and under the text.
        if let Some((from, to)) = pre.screen.selection {
            let cols = pre.screen.rows.first().map_or(0, Vec::len) as i32;
            let mut select = color(theme::TERMINAL_SELECTION);
            select.a = theme::TERMINAL_SELECTION_ALPHA;
            for row in from.row.max(0)..=to.row.min(pre.screen.rows.len() as i32 - 1) {
                let start = if row == from.row {
                    i32::from(from.col)
                } else {
                    0
                };
                let end = if row == to.row {
                    i32::from(to.col)
                } else {
                    cols - 1
                };
                if end >= start {
                    window.paint_quad(fill(
                        Bounds::new(
                            at(row as usize, start as usize),
                            gsize(cell.width * (end - start + 1) as f32, cell.height),
                        ),
                        select,
                    ));
                }
            }
        }

        // Text. A run is a stretch of ASCII cells in one style; every other
        // cell is placed on its own so wide and combined characters cannot
        // push the grid out of line.
        for (row, cells) in pre.screen.rows.iter().enumerate() {
            let mut col = 0;
            while col < cells.len() {
                let c = &cells[col];
                if c.flags.wide_spacer {
                    col += 1;
                    continue;
                }
                let style = (c.fg, c.flags);
                let mut text = String::new();
                let start = col;
                if c.ch.is_ascii() && c.zerowidth.is_empty() {
                    while col < cells.len()
                        && cells[col].ch.is_ascii()
                        && cells[col].zerowidth.is_empty()
                        && !cells[col].flags.wide_spacer
                        && (cells[col].fg, cells[col].flags) == style
                    {
                        text.push(cells[col].ch);
                        col += 1;
                    }
                } else {
                    text.push(c.ch);
                    text.extend(&c.zerowidth);
                    col += if c.flags.wide { 2 } else { 1 };
                }
                if text.trim().is_empty() && !c.flags.underline && !c.flags.strikeout {
                    continue;
                }
                paint_text(
                    window,
                    cx,
                    &pre.font,
                    font_size,
                    &text,
                    c.fg,
                    c.flags,
                    cell.height,
                    at(row, start),
                );
            }
        }

        // The cursor: a block with its character cut out when focused, an
        // outline when not.
        if let Some(cursor) = pre.screen.cursor {
            let origin = at(usize::from(cursor.row), usize::from(cursor.col));
            let under = &pre.screen.rows[usize::from(cursor.row)][usize::from(cursor.col)];
            let width = if under.flags.wide {
                cell.width * 2.
            } else {
                cell.width
            };
            let cell_bounds = Bounds::new(origin, gsize(width, cell.height));
            let shape = match cursor.shape {
                coris_terminal::CursorShapeView::Block => cell_bounds,
                coris_terminal::CursorShapeView::Underline => Bounds::new(
                    origin + point(px(0.), cell.height - px(2.)),
                    gsize(width, px(2.)),
                ),
                coris_terminal::CursorShapeView::Beam => {
                    Bounds::new(origin, gsize(px(2.), cell.height))
                }
            };
            if pre.focused {
                window.paint_quad(fill(shape, hsla(palette.cursor)));
                if cursor.shape == coris_terminal::CursorShapeView::Block && under.ch != ' ' {
                    let mut text = String::from(under.ch);
                    text.extend(&under.zerowidth);
                    paint_text(
                        window,
                        cx,
                        &pre.font,
                        font_size,
                        &text,
                        default_bg,
                        under.flags,
                        cell.height,
                        origin,
                    );
                }
            } else {
                window.paint_quad(outline(
                    shape,
                    hsla(palette.cursor),
                    gpui_kit::BorderStyle::Solid,
                ));
            }
            if let Some(marked) = &pre.marked {
                let flags = coris_terminal::CellFlags {
                    underline: true,
                    ..Default::default()
                };
                window.paint_quad(fill(
                    Bounds::new(
                        origin,
                        gsize(cell.width * marked.chars().count() as f32, cell.height),
                    ),
                    hsla(default_bg),
                ));
                paint_text(
                    window,
                    cx,
                    &pre.font,
                    font_size,
                    marked,
                    palette.foreground,
                    flags,
                    cell.height,
                    origin,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    window: &mut Window,
    cx: &mut App,
    font: &Font,
    font_size: Pixels,
    text: &str,
    fg: Rgb,
    flags: coris_terminal::CellFlags,
    line_height: Pixels,
    origin: gpui_kit::Point<Pixels>,
) {
    let mut font = font.clone();
    if flags.bold {
        font.weight = FontWeight::BOLD;
    }
    if flags.italic {
        font.style = FontStyle::Italic;
    }
    let mut fg = hsla(fg);
    if flags.dim {
        fg.a *= 0.7;
    }
    let run = TextRun {
        len: text.len(),
        font,
        color: fg,
        background_color: None,
        underline: flags.underline.then(|| UnderlineStyle {
            thickness: px(1.),
            color: Some(fg),
            wavy: false,
        }),
        strikethrough: flags.strikeout.then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(fg),
        }),
    };
    let line = window.text_system().shape_line(
        SharedString::from(text.to_owned()),
        font_size,
        &[run],
        None,
    );
    let _ = line.paint(
        origin,
        line_height,
        gpui_kit::TextAlign::Left,
        None,
        window,
        cx,
    );
}

/// Fonts that carry the Powerline and Nerd Font icons prompts draw with, for
/// the glyphs the monospace font lacks. Only the ones installed are listed.
fn icon_fallbacks(cx: &App) -> Option<gpui_kit::FontFallbacks> {
    const NAMES: [&str; 4] = [
        "Symbols Nerd Font Mono",
        "FiraCode Nerd Font Mono",
        "JetBrainsMono Nerd Font Mono",
        "MesloLGS NF",
    ];
    // Listing the installed fonts takes tens of milliseconds, so it is done
    // once, not for every frame.
    static FOUND: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let found = FOUND.get_or_init(|| {
        let installed = cx.text_system().all_font_names();
        NAMES
            .iter()
            .filter(|n| installed.iter().any(|i| i == *n))
            .map(|n| n.to_string())
            .collect()
    });
    (!found.is_empty()).then(|| gpui_kit::FontFallbacks::from_fonts(found.clone()))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Keystroke, Modifiers};

    use super::is_typed;

    fn stroke(key: &str, key_char: Option<&str>) -> Keystroke {
        Keystroke {
            modifiers: Modifiers::default(),
            key: key.into(),
            key_char: key_char.map(Into::into),
        }
    }

    #[test]
    fn enter_tab_and_escape_are_keys_even_with_a_key_char() {
        assert!(!is_typed(&stroke("enter", Some("\n")), false));
        assert!(!is_typed(&stroke("enter", Some("\r")), false));
        assert!(!is_typed(&stroke("tab", Some("\t")), false));
        assert!(!is_typed(&stroke("escape", Some("\u{1b}")), false));
        assert!(!is_typed(&stroke("backspace", Some("\u{8}")), false));
    }

    #[test]
    fn letters_and_space_are_text() {
        assert!(is_typed(&stroke("a", Some("a")), false));
        assert!(is_typed(&stroke("space", Some(" ")), false));
        assert!(is_typed(&stroke("a", Some("é")), false));
        assert!(!is_typed(&stroke("a", None), false));
        assert!(!is_typed(&stroke("a", Some("a")), true));
    }
}
