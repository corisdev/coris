//! Keys, mouse and paste, encoded the way xterm does.

use std::path::Path;

use crate::screen::{Modes, MouseMode, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F12.
    F(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    /// xterm's modifier parameter: 1 + shift 1 + alt 2 + ctrl 4.
    fn param(self) -> u8 {
        1 + u8::from(self.shift) + 2 * u8::from(self.alt) + 4 * u8::from(self.ctrl)
    }

    fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

fn csi(final_byte: char, mods: Mods, app_cursor: bool) -> Vec<u8> {
    if mods.any() {
        format!("\x1b[1;{}{final_byte}", mods.param()).into_bytes()
    } else if app_cursor {
        format!("\x1bO{final_byte}").into_bytes()
    } else {
        format!("\x1b[{final_byte}").into_bytes()
    }
}

fn tilde(n: u8, mods: Mods) -> Vec<u8> {
    if mods.any() {
        format!("\x1b[{n};{}~", mods.param()).into_bytes()
    } else {
        format!("\x1b[{n}~").into_bytes()
    }
}

/// The bytes a key sends, or `None` when it sends nothing (Shift with Page Up,
/// Page Down, Home or End scrolls the view instead, except on the alternate
/// screen, which has no history: there the program gets them).
///
/// With `option_as_meta` false, Alt does not change typed characters: the
/// platform has already turned Option plus a key into the character it types.
pub fn encode_key(key: Key, mods: Mods, modes: &Modes, option_as_meta: bool) -> Option<Vec<u8>> {
    let prefix = |mut bytes: Vec<u8>| {
        if mods.alt {
            bytes.insert(0, 0x1b);
        }
        bytes
    };
    Some(match key {
        Key::Char(c) => {
            let mut bytes = if mods.ctrl {
                match c {
                    'a'..='z' => vec![c as u8 & 0x1f],
                    'A'..='Z' => vec![c as u8 & 0x1f],
                    '@' | ' ' => vec![0],
                    '[' => vec![0x1b],
                    '\\' => vec![0x1c],
                    ']' => vec![0x1d],
                    '^' => vec![0x1e],
                    '_' => vec![0x1f],
                    '?' => vec![0x7f],
                    _ => c.to_string().into_bytes(),
                }
            } else {
                c.to_string().into_bytes()
            };
            if mods.alt && option_as_meta {
                bytes.insert(0, 0x1b);
            }
            bytes
        }
        Key::Enter => prefix(vec![b'\r']),
        Key::Backspace => prefix(vec![if mods.ctrl { 0x08 } else { 0x7f }]),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => prefix(vec![b'\t']),
        Key::Escape => prefix(vec![0x1b]),
        Key::Up => csi('A', mods, modes.app_cursor),
        Key::Down => csi('B', mods, modes.app_cursor),
        Key::Right => csi('C', mods, modes.app_cursor),
        Key::Left => csi('D', mods, modes.app_cursor),
        Key::Home | Key::End | Key::PageUp | Key::PageDown
            if mods.shift && !mods.ctrl && !modes.alt_screen =>
        {
            return None;
        }
        Key::Home => csi('H', mods, modes.app_cursor),
        Key::End => csi('F', mods, modes.app_cursor),
        Key::Insert => tilde(2, mods),
        Key::Delete => tilde(3, mods),
        Key::PageUp => tilde(5, mods),
        Key::PageDown => tilde(6, mods),
        Key::F(n @ 1..=4) => {
            let final_byte = b"PQRS"[usize::from(n - 1)] as char;
            if mods.any() {
                format!("\x1b[1;{}{final_byte}", mods.param()).into_bytes()
            } else {
                format!("\x1bO{final_byte}").into_bytes()
            }
        }
        Key::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)], mods),
        Key::F(_) => return None,
    })
}

/// What pasting `text` sends: line breaks become `\r`; with bracketed paste
/// the text is wrapped and its escape bytes are dropped so it cannot end the
/// bracket early.
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let normalised = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let clean: String = normalised.chars().filter(|&c| c != '\x1b').collect();
        let mut out = b"\x1b[200~".to_vec();
        out.extend(clean.as_bytes());
        out.extend(b"\x1b[201~");
        out
    } else {
        normalised.into_bytes()
    }
}

/// `text` typed at a shell's prompt and run: no control character but tabs
/// and line breaks, as one paste when the shell asked for that, then Enter.
/// Empty when there is nothing to run.
pub fn command_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean: String = text
        .trim_end_matches('\n')
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n'))
        .collect();
    if clean.trim().is_empty() {
        return Vec::new();
    }
    let mut out = paste_bytes(&clean, bracketed);
    out.push(b'\r');
    out
}

/// `path` as one word for a shell. `None` for a path that cannot be typed:
/// with a control character, or not text.
pub fn quote_path(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    let good = !path.chars().any(char::is_control);
    good.then(|| format!("'{}'", path.replace('\'', r"'\''")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    /// Motion with no button down.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    Move,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseInput {
    pub kind: MouseKind,
    pub button: MouseButton,
    /// Screen cell; a negative row is ignored.
    pub at: Point,
    pub mods: Mods,
}

/// The report for a mouse event, or `None` when the program did not ask for it.
pub fn encode_mouse(event: &MouseInput, modes: &Modes) -> Option<Vec<u8>> {
    let wheel = matches!(event.button, MouseButton::WheelUp | MouseButton::WheelDown);
    match modes.mouse {
        MouseMode::Off => return None,
        MouseMode::Click if event.kind == MouseKind::Move => return None,
        MouseMode::Drag if event.kind == MouseKind::Move && event.button == MouseButton::None => {
            return None;
        }
        _ => {}
    }
    if event.at.row < 0 {
        return None;
    }
    let mut code: u8 = match event.button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
        MouseButton::None => 3,
    };
    if event.mods.shift {
        code += 4;
    }
    if event.mods.alt {
        code += 8;
    }
    if event.mods.ctrl {
        code += 16;
    }
    if event.kind == MouseKind::Move {
        code += 32;
    }
    let col = u32::from(event.at.col) + 1;
    let row = event.at.row as u32 + 1;
    if modes.sgr_mouse {
        let end = if event.kind == MouseKind::Release && !wheel {
            'm'
        } else {
            'M'
        };
        Some(format!("\x1b[<{code};{col};{row}{end}").into_bytes())
    } else {
        // X10 encoding: coordinates fit one byte, so past 222 nothing is sent.
        if col > 222 || row > 222 {
            return None;
        }
        let code = if event.kind == MouseKind::Release && !wheel {
            3 + (code & !3)
        } else {
            code
        };
        Some(vec![
            0x1b,
            b'[',
            b'M',
            32 + code,
            32 + col as u8,
            32 + row as u8,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_typed_clean_and_run_once() {
        let typed =
            |text: &str, bracketed| String::from_utf8(command_bytes(text, bracketed)).unwrap();
        assert_eq!(typed("ls\n\n", false), "ls\r");
        assert_eq!(typed("a\r\nb\tc", false), "a\rb\tc\r");
        assert_eq!(typed("a\nb", true), "\x1b[200~a\rb\x1b[201~\r");
        // Nothing in the text ends the paste or presses a key.
        assert_eq!(typed("a\x1b[201~\x03b", false), "a[201~b\r");
        assert_eq!(typed(" \n\t\n", true), "");
    }

    #[test]
    fn a_path_is_quoted_as_one_word() {
        let quoted = |p: &str| quote_path(Path::new(p));
        assert_eq!(quoted("/a b/$(x);c").as_deref(), Some("'/a b/$(x);c'"));
        assert_eq!(quoted("/it's").as_deref(), Some(r"'/it'\''s'"));
        assert_eq!(quoted("/a\nb"), None);
    }

    fn none() -> Mods {
        Mods::default()
    }
    fn ctrl() -> Mods {
        Mods {
            ctrl: true,
            ..none()
        }
    }
    fn alt() -> Mods {
        Mods {
            alt: true,
            ..none()
        }
    }
    fn shift() -> Mods {
        Mods {
            shift: true,
            ..none()
        }
    }
    fn enc(key: Key, mods: Mods) -> Option<Vec<u8>> {
        encode_key(key, mods, &Modes::default(), true)
    }

    #[test]
    fn printable_text_is_utf8() {
        assert_eq!(enc(Key::Char('a'), none()), Some(b"a".to_vec()));
        assert_eq!(enc(Key::Char('ế'), none()), Some("ế".as_bytes().to_vec()));
    }

    #[test]
    fn named_keys() {
        assert_eq!(enc(Key::Enter, none()), Some(b"\r".to_vec()));
        assert_eq!(enc(Key::Backspace, none()), Some(vec![0x7f]));
        assert_eq!(enc(Key::Tab, none()), Some(b"\t".to_vec()));
        assert_eq!(enc(Key::Tab, shift()), Some(b"\x1b[Z".to_vec()));
        assert_eq!(enc(Key::Escape, none()), Some(vec![0x1b]));
        assert_eq!(enc(Key::Delete, none()), Some(b"\x1b[3~".to_vec()));
        assert_eq!(enc(Key::Insert, none()), Some(b"\x1b[2~".to_vec()));
        assert_eq!(enc(Key::PageUp, none()), Some(b"\x1b[5~".to_vec()));
        assert_eq!(enc(Key::PageDown, none()), Some(b"\x1b[6~".to_vec()));
    }

    #[test]
    fn arrows_follow_the_cursor_key_mode() {
        let app = Modes {
            app_cursor: true,
            ..Modes::default()
        };
        assert_eq!(enc(Key::Up, none()), Some(b"\x1b[A".to_vec()));
        assert_eq!(
            encode_key(Key::Up, none(), &app, true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(enc(Key::Left, none()), Some(b"\x1b[D".to_vec()));
        assert_eq!(enc(Key::Home, none()), Some(b"\x1b[H".to_vec()));
        assert_eq!(enc(Key::End, none()), Some(b"\x1b[F".to_vec()));
        assert_eq!(enc(Key::Up, ctrl()), Some(b"\x1b[1;5A".to_vec()));
    }

    #[test]
    fn function_keys() {
        assert_eq!(enc(Key::F(1), none()), Some(b"\x1bOP".to_vec()));
        assert_eq!(enc(Key::F(4), none()), Some(b"\x1bOS".to_vec()));
        assert_eq!(enc(Key::F(5), none()), Some(b"\x1b[15~".to_vec()));
        assert_eq!(enc(Key::F(12), none()), Some(b"\x1b[24~".to_vec()));
        assert_eq!(enc(Key::F(5), ctrl()), Some(b"\x1b[15;5~".to_vec()));
        assert_eq!(enc(Key::F(13), none()), None);
    }

    #[test]
    fn control_letters_and_symbols() {
        assert_eq!(enc(Key::Char('c'), ctrl()), Some(vec![3]));
        assert_eq!(enc(Key::Char('d'), ctrl()), Some(vec![4]));
        assert_eq!(enc(Key::Char('C'), ctrl()), Some(vec![3]));
        assert_eq!(enc(Key::Char('@'), ctrl()), Some(vec![0]));
        assert_eq!(enc(Key::Char('['), ctrl()), Some(vec![0x1b]));
        assert_eq!(enc(Key::Char('\\'), ctrl()), Some(vec![0x1c]));
        assert_eq!(enc(Key::Char(']'), ctrl()), Some(vec![0x1d]));
        assert_eq!(enc(Key::Char('^'), ctrl()), Some(vec![0x1e]));
        assert_eq!(enc(Key::Char('_'), ctrl()), Some(vec![0x1f]));
    }

    #[test]
    fn alt_prefixes_escape_only_when_option_is_meta() {
        let m = Modes::default();
        assert_eq!(
            encode_key(Key::Char('b'), alt(), &m, true),
            Some(b"\x1bb".to_vec())
        );
        assert_eq!(
            encode_key(Key::Char('∫'), alt(), &m, false),
            Some("∫".as_bytes().to_vec())
        );
        assert_eq!(
            encode_key(Key::Enter, alt(), &m, false),
            Some(b"\x1b\r".to_vec())
        );
    }

    #[test]
    fn shift_with_paging_keys_scrolls_instead() {
        assert_eq!(enc(Key::PageUp, shift()), None);
        assert_eq!(enc(Key::PageDown, shift()), None);
        assert_eq!(enc(Key::Home, shift()), None);
        assert_eq!(enc(Key::End, shift()), None);
        // A full-screen program has no history to scroll: it gets the keys.
        let full = Modes {
            alt_screen: true,
            ..Modes::default()
        };
        assert_eq!(
            encode_key(Key::PageUp, shift(), &full, true),
            Some(b"\x1b[5;2~".to_vec())
        );
        assert_eq!(
            encode_key(Key::End, shift(), &full, true),
            Some(b"\x1b[1;2F".to_vec())
        );
    }

    #[test]
    fn paste_normalises_and_brackets() {
        assert_eq!(paste_bytes("a\nb", false), b"a\rb".to_vec());
        assert_eq!(paste_bytes("a\r\nb", false), b"a\rb".to_vec());
        assert_eq!(paste_bytes("x", true), b"\x1b[200~x\x1b[201~".to_vec());
        assert_eq!(
            paste_bytes("a\nb", true),
            b"\x1b[200~a\rb\x1b[201~".to_vec()
        );
    }

    #[test]
    fn a_paste_cannot_end_the_bracket_early() {
        let out = paste_bytes("x\x1b[201~rm -rf", true);
        assert_eq!(out, b"\x1b[200~x[201~rm -rf\x1b[201~".to_vec());
        let end = b"\x1b[201~";
        assert_eq!(
            out.windows(end.len()).filter(|w| *w == end).count(),
            1,
            "only the closing bracket remains"
        );
    }

    fn click(button: MouseButton, kind: MouseKind, row: i32, col: u16) -> MouseInput {
        MouseInput {
            kind,
            button,
            at: Point { row, col },
            mods: none(),
        }
    }

    #[test]
    fn mouse_is_silent_unless_asked_for() {
        let e = click(MouseButton::Left, MouseKind::Press, 0, 0);
        assert_eq!(encode_mouse(&e, &Modes::default()), None);
    }

    #[test]
    fn mouse_sgr_press_release_and_wheel() {
        let m = Modes {
            mouse: MouseMode::Click,
            sgr_mouse: true,
            ..Modes::default()
        };
        let press = click(MouseButton::Left, MouseKind::Press, 4, 9);
        assert_eq!(encode_mouse(&press, &m), Some(b"\x1b[<0;10;5M".to_vec()));
        let release = click(MouseButton::Left, MouseKind::Release, 4, 9);
        assert_eq!(encode_mouse(&release, &m), Some(b"\x1b[<0;10;5m".to_vec()));
        let wheel = click(MouseButton::WheelUp, MouseKind::Press, 0, 0);
        assert_eq!(encode_mouse(&wheel, &m), Some(b"\x1b[<64;1;1M".to_vec()));
        let right = click(MouseButton::Right, MouseKind::Press, 0, 0);
        assert_eq!(encode_mouse(&right, &m), Some(b"\x1b[<2;1;1M".to_vec()));
    }

    #[test]
    fn mouse_motion_needs_drag_or_motion_mode() {
        let sgr = |mouse| Modes {
            mouse,
            sgr_mouse: true,
            ..Modes::default()
        };
        let drag = click(MouseButton::Left, MouseKind::Move, 1, 1);
        assert_eq!(encode_mouse(&drag, &sgr(MouseMode::Click)), None);
        assert_eq!(
            encode_mouse(&drag, &sgr(MouseMode::Drag)),
            Some(b"\x1b[<32;2;2M".to_vec())
        );
        let hover = click(MouseButton::None, MouseKind::Move, 1, 1);
        assert_eq!(encode_mouse(&hover, &sgr(MouseMode::Drag)), None);
        assert_eq!(
            encode_mouse(&hover, &sgr(MouseMode::Motion)),
            Some(b"\x1b[<35;2;2M".to_vec())
        );
    }

    #[test]
    fn mouse_x10_encoding_and_limits() {
        let m = Modes {
            mouse: MouseMode::Click,
            ..Modes::default()
        };
        let press = click(MouseButton::Left, MouseKind::Press, 0, 0);
        assert_eq!(
            encode_mouse(&press, &m),
            Some(vec![0x1b, b'[', b'M', 32, 33, 33])
        );
        let release = click(MouseButton::Left, MouseKind::Release, 0, 0);
        assert_eq!(
            encode_mouse(&release, &m),
            Some(vec![0x1b, b'[', b'M', 35, 33, 33])
        );
        let far = click(MouseButton::Left, MouseKind::Press, 0, 300);
        assert_eq!(encode_mouse(&far, &m), None);
    }
}
