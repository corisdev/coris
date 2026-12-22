//! Behaviour of a real terminal: a `/bin/sh` in a PTY, read back through `screen()`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coris_terminal::{
    ExitState, Mods, Palette, Point, Rgb, Screen, SelectKind, SpawnCommand, Terminal,
    TerminalError, TerminalSize,
};

fn palette() -> Palette {
    let mut ansi = [Rgb::default(); 16];
    for (i, c) in ansi.iter_mut().enumerate() {
        *c = Rgb::new(10 + i as u8, 20, 30);
    }
    Palette {
        ansi,
        foreground: Rgb::new(200, 200, 200),
        background: Rgb::new(10, 10, 10),
        cursor: Rgb::new(255, 255, 255),
        selection: Rgb::new(0, 0, 100),
    }
}

fn cmd(program: &str, args: &[&str]) -> SpawnCommand {
    SpawnCommand {
        program: Some(program.into()),
        args: args.iter().map(|a| a.to_string()).collect(),
        ..SpawnCommand::default()
    }
}

fn spawn(command: SpawnCommand) -> Terminal {
    Terminal::spawn(command, TerminalSize::default(), palette(), Arc::new(|| {})).unwrap()
}

fn sh(script: &str) -> Terminal {
    spawn(cmd("/bin/sh", &["-c", script]))
}

/// Polls until `cond` holds for the screen, or fails after 5 seconds.
fn wait_for(t: &Terminal, what: &str, cond: impl Fn(&Screen) -> bool) -> Screen {
    let start = Instant::now();
    loop {
        let screen = t.screen();
        if cond(&screen) {
            return screen;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out waiting for {what}; screen:\n{}",
            screen.text()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_text(t: &Terminal, needle: &str) -> Screen {
    wait_for(t, needle, |s| s.text().contains(needle))
}

fn wait_exit(t: &Terminal) -> ExitState {
    let start = Instant::now();
    loop {
        if let Some(state) = t.exit() {
            return state;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "child did not exit"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn input_is_echoed_back() {
    let t = spawn(cmd("cat", &[]));
    t.text("hello\r");
    wait_text(&t, "hello");
}

#[test]
fn notify_is_called_for_output_and_for_exit() {
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    let t = Terminal::spawn(
        cmd("/bin/sh", &["-c", "printf hi"]),
        TerminalSize::default(),
        palette(),
        Arc::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
        }),
    )
    .unwrap();
    wait_exit(&t);
    wait_text(&t, "hi");
    assert!(count.load(Ordering::SeqCst) >= 2);
}

#[test]
fn ansi_colours_come_from_the_palette() {
    let t = sh("printf '\\033[31mx'");
    let s = wait_text(&t, "x");
    assert_eq!(s.rows[0][0].ch, 'x');
    assert_eq!(s.rows[0][0].fg, palette().ansi[1]);
    assert_eq!(s.rows[0][1].fg, palette().foreground);
}

#[test]
fn true_colour_and_256_colours() {
    let t = sh("printf '\\033[38;2;1;2;3mx\\033[38;5;196my'");
    let s = wait_text(&t, "xy");
    assert_eq!(s.rows[0][0].fg, Rgb::new(1, 2, 3));
    assert_eq!(s.rows[0][1].fg, Rgb::new(255, 0, 0));
}

#[test]
fn styles_and_inverse() {
    let t = sh("printf '\\033[1;3;4mb\\033[0;7mi'");
    let s = wait_text(&t, "bi");
    let b = &s.rows[0][0];
    assert!(b.flags.bold && b.flags.italic && b.flags.underline);
    let i = &s.rows[0][1];
    assert_eq!(i.fg, palette().background, "inverse swaps the colours");
    assert_eq!(i.bg, palette().foreground);
}

#[test]
fn alternate_screen_hides_and_restores_the_main_screen() {
    let t = sh(
        "printf main; printf '\\033[?1049h'; printf alt; read x; printf '\\033[?1049l'; sleep 5",
    );
    let s = wait_for(&t, "alternate screen", |s| {
        s.modes.alt_screen && s.text().contains("alt")
    });
    assert!(!s.text().contains("main"));
    t.text("\r");
    let s = wait_for(&t, "main screen back", |s| {
        !s.modes.alt_screen && s.text().contains("main")
    });
    assert!(!s.text().contains("alt"));
}

#[test]
fn resize_reaches_the_program() {
    let t = sh("read x; stty size; sleep 5");
    t.resize(TerminalSize {
        rows: 30,
        cols: 100,
        ..TerminalSize::default()
    });
    t.text("\r");
    wait_text(&t, "30 100");
    assert_eq!(t.screen().rows.len(), 30);
    assert_eq!(t.screen().rows[0].len(), 100);
}

#[test]
fn bracketed_paste_is_wrapped_only_when_asked() {
    let t = sh("printf '\\033[?2004h'; cat -v");
    wait_for(&t, "bracketed paste mode", |s| s.modes.bracketed_paste);
    t.paste("hi");
    wait_text(&t, "[200~hi");
    let plain = spawn(cmd("cat", &["-v"]));
    plain.paste("yo");
    wait_text(&plain, "yo");
    assert!(!plain.screen().text().contains("[200~"));
}

#[test]
fn exit_code_and_signal_are_reported() {
    assert_eq!(wait_exit(&sh("exit 3")), ExitState::Code(3));
    assert_eq!(wait_exit(&sh("exit 0")), ExitState::Code(0));
    assert!(matches!(
        wait_exit(&sh("kill -TERM $$")),
        ExitState::Signal(_)
    ));
}

#[test]
fn a_missing_program_is_a_spawn_error_naming_it() {
    let err = Terminal::spawn(
        cmd("/nonexistent/coris-shell", &[]),
        TerminalSize::default(),
        palette(),
        Arc::new(|| {}),
    )
    .err()
    .expect("must fail");
    match err {
        TerminalError::Spawn { program, message } => {
            assert_eq!(program, "/nonexistent/coris-shell");
            assert!(!message.is_empty());
        }
        other => panic!("unexpected error {other}"),
    }
}

#[test]
fn the_working_directory_and_environment_are_set() {
    let dir = tempfile::tempdir().unwrap();
    let name = dir
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let t = spawn(SpawnCommand {
        cwd: Some(dir.path().to_path_buf()),
        env: [("CORIS_TEST".to_string(), "yes".to_string())].into(),
        ..cmd(
            "/bin/sh",
            &["-c", "pwd; echo $TERM $COLORTERM $TERM_PROGRAM $CORIS_TEST"],
        )
    });
    let s = wait_text(&t, "xterm-256color truecolor Coris yes");
    assert!(
        s.text().contains(&name),
        "pwd shows the folder:\n{}",
        s.text()
    );
}

#[test]
fn the_cursor_moves_where_the_program_says() {
    let t = sh("printf '\\033[5;10H'; sleep 5");
    let s = wait_for(&t, "cursor", |s| {
        s.cursor.is_some_and(|c| c.row == 4 && c.col == 9)
    });
    assert!(s.cursor.is_some());
}

#[test]
fn wide_characters_take_two_cells() {
    let t = sh("printf 日");
    let s = wait_text(&t, "日");
    assert_eq!(s.rows[0][0].ch, '日');
    assert!(s.rows[0][0].flags.wide);
    assert!(s.rows[0][1].flags.wide_spacer);
}

#[test]
fn combining_marks_stay_with_their_base_character() {
    let t = sh("printf 'e\\314\\201x'");
    let s = wait_for(&t, "combined e", |s| {
        s.rows[0][0].ch == 'e' && s.rows[0][1].ch == 'x'
    });
    assert_eq!(s.rows[0][0].zerowidth, vec!['\u{301}']);
}

#[test]
fn long_lines_wrap_and_rewrap_on_resize() {
    let t = sh("printf '%0120d' 0; sleep 5");
    let s = wait_for(&t, "120 digits", |s| s.row_text(1).len() == 40);
    assert_eq!(s.row_text(0).len(), 80);
    t.resize(TerminalSize {
        cols: 160,
        ..TerminalSize::default()
    });
    wait_for(&t, "rewrapped", |s| s.row_text(0).len() == 120);
}

#[test]
fn queries_from_the_program_are_answered() {
    // The reply lands on the program's input and the tty echoes it.
    let t = sh("printf '\\033[6n'; sleep 5");
    wait_text(&t, "^[[1;1R");
    let t = sh("printf '\\033]10;?\\007'; sleep 5");
    wait_text(&t, "rgb:c8c8/c8c8/c8c8");
}

#[test]
fn a_program_can_set_the_clipboard_but_not_read_it() {
    let t = sh("printf '\\033]52;c;aGk=\\007'; sleep 5");
    let start = Instant::now();
    let copied = loop {
        if let Some(text) = t.take_clipboard() {
            break text;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "no clipboard text"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(copied, "hi");
    assert_eq!(t.take_clipboard(), None, "taken once");

    let t = sh("printf '\\033]52;c;?\\007'; sleep 0.3; printf done; sleep 5");
    let s = wait_text(&t, "done");
    assert!(
        !s.text().contains("]52"),
        "nothing was sent back:\n{}",
        s.text()
    );
}

#[test]
fn focus_reports_are_sent_only_when_asked() {
    let t = sh("printf '\\033[?1004h'; cat -v");
    wait_for(&t, "focus reporting", |s| s.modes.focus_reporting);
    t.focus_changed(true);
    wait_text(&t, "^[[I");
    t.focus_changed(false);
    wait_text(&t, "^[[O");
    let plain = spawn(cmd("cat", &["-v"]));
    plain.focus_changed(true);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!plain.screen().text().contains("^[[I"));
}

#[test]
fn dropping_a_terminal_stops_its_program() {
    let t = spawn(cmd("sleep", &["30"]));
    let pid = t.pid().to_string();
    let alive = |pid: &str| {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(alive(&pid));
    drop(t);
    let start = Instant::now();
    while alive(&pid) {
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "sleep still running"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_foreground_program_is_named_while_it_runs() {
    // An interactive sh has job control, so `sleep` gets its own process group.
    let t = spawn(cmd("/bin/sh", &["-i"]));
    assert!(t.foreground().is_shell);
    t.text("sleep 2\r");
    let start = Instant::now();
    let fg = loop {
        let fg = t.foreground();
        if !fg.is_shell {
            break fg;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "sleep never became foreground"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(fg.name, "sleep");
    let start = Instant::now();
    while !t.foreground().is_shell {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "shell never came back"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(t.foreground().name, "sh");
}

#[test]
fn keys_reach_the_program() {
    let t = spawn(cmd("cat", &["-v"]));
    t.key(coris_terminal::Key::Char('a'), Mods::default());
    t.key(coris_terminal::Key::Up, Mods::default());
    wait_text(&t, "a^[[A");
}

#[test]
fn scrollback_keeps_ten_thousand_lines_and_selection_copies_text() {
    let t = sh("seq 1 20000; sleep 5");
    wait_for(&t, "end of output", |s| s.text().contains("20000"));
    t.scroll(1_000_000);
    let top = t.screen();
    assert!(top.display_offset > 0);
    assert!(top.display_offset <= coris_terminal::SCROLLBACK_LINES);
    // 20000 lines + prompt rows: the oldest kept line is far above line 1.
    let first: u32 = top.row_text(0).trim().parse().unwrap();
    assert!(
        first > 9_000,
        "history is capped, first kept line is {first}"
    );

    t.scroll_to_bottom();
    assert_eq!(t.screen().display_offset, 0);

    // Select the first two visible rows.
    t.select_start(Point { row: 0, col: 0 }, SelectKind::Simple);
    t.select_update(Point { row: 1, col: 10 });
    let text = t.selected_text().unwrap();
    assert_eq!(text.lines().count(), 2);
    t.clear_selection();
    assert_eq!(t.selected_text(), None);
}

#[test]
fn last_lines_reach_back_into_the_history_and_drop_trailing_blanks() {
    let t = sh("seq 1 200; sleep 5");
    wait_for(&t, "end of output", |s| s.text().contains("200"));
    let lines = t.last_lines(100);
    assert_eq!(lines.len(), 100);
    assert_eq!(lines.last().map(String::as_str), Some("200"));
    assert_eq!(lines.first().map(String::as_str), Some("101"));
    assert!(t.last_lines(3).iter().all(|l| !l.is_empty()));
}

#[test]
fn a_wrapped_line_is_copied_as_one_line_without_trailing_blanks() {
    let t = sh("printf '%0100d' 0; sleep 5");
    wait_for(&t, "100 digits", |s| s.row_text(1).len() == 20);
    t.select_start(Point { row: 0, col: 0 }, SelectKind::Line);
    t.select_update(Point { row: 0, col: 0 });
    assert_eq!(t.selected_text().unwrap().trim_end().len(), 100);
}

#[test]
fn double_click_selects_a_word() {
    let t = sh("printf 'alpha beta'; sleep 5");
    wait_text(&t, "alpha beta");
    t.select_start(Point { row: 0, col: 7 }, SelectKind::Word);
    t.select_update(Point { row: 0, col: 7 });
    assert_eq!(t.selected_text().as_deref(), Some("beta"));
}

#[test]
fn ctrl_c_stops_a_flood_of_output_quickly() {
    // `yes` writes as fast as the reader drains; the keystroke must still get
    // through and the screen must stay readable meanwhile (SC-004).
    let t = spawn(cmd("/bin/sh", &["-c", "exec yes"]));
    wait_text(&t, "y");
    std::thread::sleep(Duration::from_secs(2));
    let read = Instant::now();
    let _ = t.screen();
    assert!(
        read.elapsed() < Duration::from_millis(200),
        "screen() stalled"
    );
    let sent = Instant::now();
    t.text("\x03");
    wait_exit(&t);
    assert!(
        sent.elapsed() < Duration::from_millis(200),
        "ctrl-c took {:?}",
        sent.elapsed()
    );
}

#[test]
fn many_terminals_spawn_at_once() {
    // macOS fails some concurrent `/dev/ptmx` opens; spawn must absorb that.
    let threads: Vec<_> = (0..32)
        .map(|_| std::thread::spawn(|| wait_exit(&sh("exit 0"))))
        .collect();
    for t in threads {
        assert_eq!(t.join().unwrap(), ExitState::Code(0));
    }
}

#[test]
fn interrupt_ends_what_runs_in_the_terminal() {
    let t = sh("echo ready; sleep 30; echo not reached");
    wait_text(&t, "ready");
    t.interrupt();
    assert_ne!(wait_exit(&t), ExitState::Code(0));
    assert!(!t.screen().text().contains("not reached"));
}

#[test]
fn kill_ends_a_program_that_ignores_the_interrupt() {
    let t = sh("trap '' INT; echo ready; sleep 30");
    wait_text(&t, "ready");
    t.interrupt();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(t.exit(), None);
    t.kill();
    assert!(matches!(wait_exit(&t), ExitState::Signal(_)));
    // Signalling an ended terminal does nothing.
    t.interrupt();
    t.kill();
}

#[test]
fn clear_keeps_the_cursors_line_and_forgets_the_rest() {
    let t = sh("seq 1 200; printf 'ask> '; exec cat");
    wait_text(&t, "ask>");
    t.select_start(Point { row: 0, col: 0 }, SelectKind::Line);
    t.clear();
    let s = t.screen();
    assert_eq!(s.text().trim(), "ask>");
    assert_eq!(s.row_text(0).trim(), "ask>");
    assert_eq!(s.cursor.map(|c| (c.row, c.col)), Some((0, 5)));
    assert_eq!(s.selection, None);
    t.scroll_to_top();
    assert!(!t.scrolled_back(), "no history is left");
    // What comes next follows the line that was kept.
    t.text("hi\r");
    let s = wait_for(&t, "the echo", |s| s.row_text(1).contains("hi"));
    assert_eq!(s.row_text(0).trim(), "ask> hi");
}

#[test]
fn clear_keeps_every_row_of_a_wrapped_line() {
    // 100 characters in 80 columns: two rows.
    let t = sh("seq 1 50; printf 'x%.0s' $(seq 1 99); printf 'y'; exec cat");
    wait_text(&t, "y");
    t.clear();
    let s = t.screen();
    assert_eq!(s.row_text(0).trim().len(), 80);
    assert_eq!(s.row_text(1).trim(), format!("{}y", "x".repeat(19)));
    assert_eq!(s.cursor.map(|c| c.row), Some(1));
}

#[test]
fn clear_leaves_a_full_screen_program_alone() {
    let t = sh("printf '\\033[?1049hfull screen'; exec cat");
    wait_text(&t, "full screen");
    t.clear();
    assert!(t.screen().text().contains("full screen"));
}

/// Whoever sees the exit reads the output next (a failed task's, 033).
#[test]
fn all_output_is_on_the_screen_once_the_exit_is_known() {
    for _ in 0..40 {
        let t = sh("seq 1 3000; echo end");
        let start = Instant::now();
        while t.exit().is_none() {
            assert!(start.elapsed() < Duration::from_secs(5), "no exit");
            std::hint::spin_loop();
        }
        assert_eq!(t.last_lines(1), ["end"]);
    }
}
