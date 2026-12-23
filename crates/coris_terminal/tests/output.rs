//! A screen without a program (`specs/073-background-tasks`, research R9).

use std::path::PathBuf;

use coris_terminal::{
    Found, Key, LinkTarget, Mods, MouseButton, MouseInput, MouseKind, Palette, Places, Point, Rgb,
    SelectKind, Step, Terminal, TerminalSize, resolve,
};

fn palette() -> Palette {
    Palette {
        ansi: std::array::from_fn(|i| Rgb::new(10 + i as u8, 20, 30)),
        foreground: Rgb::new(200, 200, 200),
        background: Rgb::new(10, 10, 10),
        cursor: Rgb::new(255, 255, 255),
        selection: Rgb::new(0, 0, 100),
    }
}

fn output(rows: u16, cols: u16) -> Terminal {
    let size = TerminalSize {
        rows,
        cols,
        ..TerminalSize::default()
    };
    Terminal::output(Some("/work".into()), size, palette())
}

fn rows(t: &Terminal) -> Vec<String> {
    let screen = t.screen();
    let text = |row: &Vec<coris_terminal::Cell>| row.iter().map(|c| c.ch).collect::<String>();
    let rows = screen.rows.iter();
    rows.map(|r| text(r).trim_end().to_owned()).collect()
}

#[test]
fn text_looks_as_in_a_terminal() {
    let t = output(4, 20);
    t.feed(b"\x1b[31mred\x1b[0m plain\n 10%\r 50%");
    // A sequence and a character may come in pieces.
    t.feed(b"\r100%\nab\x1b[3");
    t.feed("1mc\u{e9}".as_bytes().split_at(4).0);
    t.feed("1mc\u{e9}".as_bytes().split_at(4).1);
    assert_eq!(rows(&t), ["red plain", "100%", "abc\u{e9}", ""]);
    let cells = t.screen().rows;
    assert_ne!(cells[0][0].fg, cells[0][4].fg);
    assert_eq!(cells[0][0].fg, cells[2][2].fg);
    assert_eq!(t.screen().cursor, None, "nothing is typed here");
    assert_eq!(t.all_text(), "red plain\n100%\nabc\u{e9}");
}

#[test]
fn a_view_that_is_scrolled_back_stands_still() {
    let t = output(3, 10);
    let lines =
        |from: usize, to: usize| -> String { (from..to).map(|n| format!("{n}\n")).collect() };
    t.feed(lines(0, 50).as_bytes());
    assert!(!t.scrolled_back());
    assert_eq!(rows(&t), ["48", "49", ""]);
    t.scroll(10);
    let before = rows(&t);
    t.feed(lines(50, 200).as_bytes());
    assert_eq!(rows(&t), before);
    t.scroll_to_bottom();
    assert_eq!(rows(&t), ["198", "199", ""]);
    assert!(!t.history_is_full());
    t.feed("x\n".repeat(coris_terminal::SCROLLBACK_LINES).as_bytes());
    assert!(t.history_is_full());
}

#[test]
fn reset_starts_anew() {
    let t = output(3, 10);
    t.feed("old\n".repeat(20).as_bytes());
    // In colour, on the other screen and inside a sequence.
    t.feed(b"\x1b[31m\x1b[?1049h\x1b[3");
    t.reset();
    t.feed(b"new");
    assert_eq!(t.all_text(), "new");
    assert_eq!(t.screen().rows[0][0].fg, palette().foreground);
    assert!(!t.modes().alt_screen);
}

#[test]
fn links_start_at_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    std::fs::write(dir.join("a.rs"), "").unwrap();
    let size = TerminalSize::default();
    let t = Terminal::output(Some(dir.clone()), size, palette());
    t.feed(b"a.rs:3 https://coris.dev\n");
    assert_eq!(coris_terminal::folder_of(t.shell_pid()), None);
    let link = |col| {
        let places = Places {
            now: None,
            start: t.start_folder().map(PathBuf::from),
            folders: Vec::new(),
            home: None,
        };
        let found = t.link_candidates(Point { row: 0, col });
        resolve(&found, &places).map(|l| l.target)
    };
    assert!(
        matches!(link(1), Some(LinkTarget::File { path, line: Some(3), .. })
        if path == dir.join("a.rs"))
    );
    assert!(matches!(link(12), Some(LinkTarget::Web(url)) if url == "https://coris.dev"));
}

#[test]
fn find_reads_the_history() {
    let t = output(3, 20);
    t.feed(b"needle one\n");
    t.feed("line\n".repeat(20).as_bytes());
    t.feed(b"needle two\n");
    let find = |line: &str| -> Vec<std::ops::Range<usize>> {
        line.match_indices("needle")
            .map(|(at, s)| at..at + s.len())
            .collect()
    };
    assert!(t.finder().step(&find, Step::Bottom, None));
    let count = |current| Found {
        total: 2,
        current: Some(current),
    };
    assert_eq!(t.finder().count(&find), count(2));
    assert!(t.finder().step(&find, Step::Above, None));
    assert_eq!(t.finder().count(&find), count(1));
    assert_eq!(rows(&t)[0], "needle one");
}

/// FR-010: nothing in the text runs, answers, or reaches the clipboard, and
/// it cannot ask for input.
#[test]
fn nothing_goes_anywhere() {
    let t = output(3, 20);
    // Clipboard, cursor position, colour and attributes; then mouse reports,
    // focus reports, bracketed paste and the alternate screen's scrolling.
    t.feed(b"\x1b]52;c;aGk=\x07\x1b]52;c;?\x07\x1b[6n\x1b]10;?\x07\x1b[c");
    t.feed(b"\x1b[?1003h\x1b[?1006h\x1b[?1004h\x1b[?2004h\x1b[?1007h");
    t.feed("line\n".repeat(20).as_bytes());
    assert_eq!(t.take_clipboard(), None);
    assert_eq!(t.modes(), coris_terminal::Modes::default());
    assert_eq!(t.screen().modes, coris_terminal::Modes::default());
    t.scroll(5);
    let before = rows(&t);
    t.write(b"w");
    t.key(Key::Enter, Mods::default());
    t.text("t");
    t.paste("p");
    t.run("r");
    t.focus_changed(true);
    t.interrupt();
    t.kill();
    let press = MouseInput {
        kind: MouseKind::Press,
        button: MouseButton::Left,
        at: Point::default(),
        mods: Mods::default(),
    };
    assert!(!t.mouse(press));
    assert_eq!(rows(&t), before, "nor does the view move");
    assert_eq!((t.exit(), t.pid(), t.at_prompt()), (None, 0, false));
    // Reading still works.
    t.select_start(Point::default(), SelectKind::Word);
    assert_eq!(t.selected_text().as_deref(), Some("line"));
    assert!(t.is_output());
}
