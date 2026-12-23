//! What the view draws: a plain snapshot of the screen, with colours resolved.

use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::{Cell as GridCell, Flags};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#rrggbb`.
    pub fn hex(s: &str) -> Option<Self> {
        let s = s.strip_prefix('#')?;
        if s.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(Self::new((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }

    fn dim(self) -> Self {
        let f = |c: u8| (u16::from(c) * 2 / 3) as u8;
        Self::new(f(self.r), f(self.g), f(self.b))
    }
}

/// The colours a terminal needs from the theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    pub ansi: [Rgb; 16],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
}

impl Palette {
    /// Colour `i` of the xterm 256 table: 16 from `ansi`, a 6x6x6 cube, 24 greys.
    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[usize::from(i)],
            16..=231 => {
                let n = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
                Rgb::new(level(n / 36), level(n / 6 % 6), level(n % 6))
            }
            232..=255 => {
                let v = 8 + 10 * (i - 232);
                Rgb::new(v, v, v)
            }
        }
    }

    /// Colour for a named or numbered table entry the emulator asks about
    /// (0-255, then the special entries 256 and up).
    pub fn by_index(&self, index: usize) -> Rgb {
        match index {
            0..=255 => self.indexed(index as u8),
            256 | 267 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            259..=266 => self.ansi[index - 259].dim(),
            268 => self.foreground.dim(),
            _ => self.foreground,
        }
    }

    fn resolve(&self, color: Color) -> Rgb {
        match color {
            Color::Spec(c) => Rgb::new(c.r, c.g, c.b),
            Color::Indexed(i) => self.indexed(i),
            Color::Named(n) => self.by_index(n as usize),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellFlags {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
    pub dim: bool,
    pub wide: bool,
    pub wide_spacer: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    /// Combining marks that belong to `ch`.
    pub zerowidth: Vec<char>,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: CellFlags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShapeView {
    Block,
    Underline,
    Beam,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorView {
    pub row: u16,
    pub col: u16,
    pub shape: CursorShapeView,
}

/// A position on the visible screen. A negative `row` is scrollback above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Point {
    pub row: i32,
    pub col: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MouseMode {
    #[default]
    Off,
    /// Press and release.
    Click,
    /// Plus motion while a button is down.
    Drag,
    /// Plus all motion.
    Motion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modes {
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub mouse: MouseMode,
    pub sgr_mouse: bool,
    pub alt_screen: bool,
    pub alternate_scroll: bool,
    pub focus_reporting: bool,
}

impl Modes {
    pub(crate) fn from_term(mode: TermMode) -> Self {
        let mouse = if mode.contains(TermMode::MOUSE_MOTION) {
            MouseMode::Motion
        } else if mode.contains(TermMode::MOUSE_DRAG) {
            MouseMode::Drag
        } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
            MouseMode::Click
        } else {
            MouseMode::Off
        };
        Self {
            app_cursor: mode.contains(TermMode::APP_CURSOR),
            bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            mouse,
            sgr_mouse: mode.contains(TermMode::SGR_MOUSE),
            alt_screen: mode.contains(TermMode::ALT_SCREEN),
            alternate_scroll: mode.contains(TermMode::ALTERNATE_SCROLL),
            focus_reporting: mode.contains(TermMode::FOCUS_IN_OUT),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// `rows` x `cols` cells.
    pub rows: Vec<Vec<Cell>>,
    pub cursor: Option<CursorView>,
    /// Inclusive, normalised.
    pub selection: Option<(Point, Point)>,
    /// What the search matches, when there is one.
    pub matches: Vec<crate::Span>,
    /// Lines scrolled back from the bottom.
    pub display_offset: usize,
    pub modes: Modes,
}

impl Screen {
    /// The text of row `row`, trailing blanks removed.
    pub fn row_text(&self, row: usize) -> String {
        let mut s = String::new();
        if let Some(cells) = self.rows.get(row) {
            for c in cells.iter().filter(|c| !c.flags.wide_spacer) {
                s.push(c.ch);
                s.extend(&c.zerowidth);
            }
        }
        s.trim_end().to_string()
    }

    /// All rows joined with newlines, trailing blank rows removed.
    pub fn text(&self) -> String {
        let lines: Vec<String> = (0..self.rows.len()).map(|r| self.row_text(r)).collect();
        lines.join("\n").trim_end().to_string()
    }
}

pub(crate) fn cursor_shape(shape: CursorShape) -> Option<CursorShapeView> {
    match shape {
        CursorShape::Block | CursorShape::HollowBlock => Some(CursorShapeView::Block),
        CursorShape::Underline => Some(CursorShapeView::Underline),
        CursorShape::Beam => Some(CursorShapeView::Beam),
        CursorShape::Hidden => None,
    }
}

/// Copies one grid cell, with inverse and hidden applied.
pub(crate) fn view_cell(cell: &GridCell, palette: &Palette) -> Cell {
    let f = cell.flags;
    let mut fg = palette.resolve(cell.fg);
    let mut bg = palette.resolve(cell.bg);
    if f.contains(Flags::DIM) && !f.contains(Flags::BOLD) {
        fg = fg.dim();
    }
    if f.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    let hidden = f.contains(Flags::HIDDEN);
    let _ = NamedColor::Foreground;
    Cell {
        ch: if hidden { ' ' } else { cell.c },
        zerowidth: if hidden {
            Vec::new()
        } else {
            cell.zerowidth().map(<[char]>::to_vec).unwrap_or_default()
        },
        fg,
        bg,
        flags: CellFlags {
            bold: f.contains(Flags::BOLD),
            italic: f.contains(Flags::ITALIC),
            underline: f.intersects(Flags::ALL_UNDERLINES),
            strikeout: f.contains(Flags::STRIKEOUT),
            dim: f.contains(Flags::DIM),
            wide: f.contains(Flags::WIDE_CHAR),
            wide_spacer: f.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Palette {
        let mut ansi = [Rgb::default(); 16];
        for (i, c) in ansi.iter_mut().enumerate() {
            *c = Rgb::new(i as u8, 0, 0);
        }
        Palette {
            ansi,
            foreground: Rgb::new(200, 200, 200),
            background: Rgb::new(10, 10, 10),
            cursor: Rgb::new(255, 255, 255),
            selection: Rgb::new(0, 0, 100),
        }
    }

    #[test]
    fn indexed_covers_the_xterm_table() {
        let p = palette();
        assert_eq!(p.indexed(0), Rgb::new(0, 0, 0));
        assert_eq!(p.indexed(15), Rgb::new(15, 0, 0));
        assert_eq!(p.indexed(16), Rgb::new(0, 0, 0));
        assert_eq!(p.indexed(196), Rgb::new(255, 0, 0));
        assert_eq!(p.indexed(231), Rgb::new(255, 255, 255));
        assert_eq!(p.indexed(232), Rgb::new(8, 8, 8));
        assert_eq!(p.indexed(255), Rgb::new(238, 238, 238));
    }

    #[test]
    fn special_entries_map_to_theme_colours() {
        let p = palette();
        assert_eq!(p.by_index(256), p.foreground);
        assert_eq!(p.by_index(257), p.background);
        assert_eq!(p.by_index(258), p.cursor);
    }

    #[test]
    fn hex_parses_six_digits() {
        assert_eq!(Rgb::hex("#282c34"), Some(Rgb::new(0x28, 0x2c, 0x34)));
        assert_eq!(Rgb::hex("282c34"), None);
        assert_eq!(Rgb::hex("#fff"), None);
    }
}
