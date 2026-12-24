//! Behaviour of a real terminal: a `/bin/sh` in a PTY, read back through `screen()`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use coris_terminal::{
    ExitState, Mods, Palette, Point, Rgb, Screen, SelectKind, SpawnCommand, Terminal,
    TerminalError, TerminalSize, folder_of, output_tap,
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

fn wait_until(what: &str, cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A `/bin/sh` as New Terminal opens one, without the user's start-up files.
fn shell() -> Terminal {
    let t = spawn(SpawnCommand {
        shell: true,
        env: [("PS1".into(), "ready> ".into())].into(),
        ..cmd("/bin/sh", &[])
    });
    wait_text(&t, "ready>");
    t
}

#[test]
fn the_folder_follows_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap();
    let gone = real.join("gone");
    std::fs::create_dir(&gone).unwrap();
    let t = shell();
    t.text(&format!("cd '{}'\r", gone.display()));
    wait_until("the folder", || {
        folder_of(t.shell_pid()) == Some(gone.clone())
    });
    std::fs::remove_dir(&gone).unwrap();
    wait_until("no folder", || folder_of(t.shell_pid()).is_none());
}

#[test]
fn a_shell_is_at_its_prompt_only_while_nothing_else_has_the_terminal() {
    let t = shell();
    wait_until("the prompt", || t.at_prompt());
    t.run("echo one\necho two");
    wait_text(&t, "two");
    wait_until("the prompt again", || t.at_prompt());
    t.run("sleep 30");
    wait_until("the program", || !t.at_prompt());
    t.interrupt();
    wait_until("the prompt after it", || t.at_prompt());
    t.run("printf '\\033[?1049h'");
    wait_until("a full screen", || !t.at_prompt());
    t.run("printf '\\033[?1049l'");
    wait_until("the prompt after it", || t.at_prompt());
    t.run("exec cat");
    wait_until("another program in its place", || !t.at_prompt());
    let t = shell();
    t.run("exit");
    wait_exit(&t);
    assert!(!t.at_prompt());
}

#[test]
fn only_a_shell_opened_as_one_has_a_prompt() {
    let task = sh("printf up; read x");
    wait_text(&task, "up");
    assert!(!task.at_prompt());
    let cat = spawn(cmd("cat", &[]));
    cat.text("up\r");
    wait_text(&cat, "up");
    assert!(!cat.at_prompt());
}

#[test]
fn a_held_view_stands_still_while_output_arrives() {
    let t = shell();
    t.run("i=0; while [ $i -lt 100 ]; do echo row-$i; i=$((i+1)); done; echo target");
    wait_for(&t, "the output", |s| s.text().contains("\ntarget"));
    let find = |line: &str| -> Vec<std::ops::Range<usize>> {
        let at = (line == "target").then_some(0..6);
        at.into_iter().collect()
    };
    assert!(t.finder().step(&find, coris_terminal::Step::Bottom, None));
    t.hold_view(true);
    let before = t.screen_with(Some(&find));
    assert_eq!(before.matches.len(), 1);
    t.write(b"");
    t.text("");
    let first = before.text().lines().next().unwrap().to_owned();
    // `run` would go to the bottom, as typing does.
    t.write(
        b"i=0; while [ $i -lt 100 ]; do echo new-$i; i=$((i+1)); done; echo last > /dev/null\r",
    );
    std::thread::sleep(Duration::from_millis(500));
    let held = t.screen_with(Some(&find));
    assert_eq!(held.text().lines().next(), Some(first.as_str()));
    assert_eq!(held.matches, before.matches);
    assert_eq!(t.finder().count(&find).current, Some(1));
    t.hold_view(false);
    t.text("\r");
    wait_text(&t, "new-99");
}

/// `071` SC-003 and SC-004: a link in full history, a search of 10,000 full
/// lines, and Ctrl C while 100 MB arrive and are searched.
#[test]
#[ignore = "timing; run with --release -- --ignored --nocapture"]
fn links_and_find_are_quick_in_a_full_history() {
    use coris_terminal::{Places, Step, resolve};
    let t = shell();
    let line = "abcdefghi ".repeat(8);
    t.run(&format!(
        "yes '{}' | head -n 12000; echo src/lib.rs:1; echo e''nd",
        &line[..79]
    ));
    wait_text(&t, "\nend");
    let screen = t.screen().text();
    let row = screen.lines().position(|l| l == "src/lib.rs:1").unwrap();

    let start = Instant::now();
    let at = Point {
        row: row as i32,
        col: 3,
    };
    let candidates = t.link_candidates(at);
    let places = Places {
        now: folder_of(t.shell_pid()),
        start: Some(env!("CARGO_MANIFEST_DIR").into()),
        ..Places::default()
    };
    assert!(resolve(&candidates, &places).is_some());
    println!("link: {:?}", start.elapsed());

    for pattern in ["(?i)abc", "(?i)no such text"] {
        let pattern = regex::Regex::new(pattern).unwrap();
        let find = |line: &str| pattern.find_iter(line).map(|m| m.range()).collect();
        let start = Instant::now();
        t.finder().step(&find, Step::Bottom, None);
        let step = start.elapsed();
        t.screen_with(Some(&find));
        let drawn = start.elapsed();
        let found = t.finder().count(&find);
        println!(
            "{pattern}: selected {step:?}, drawn {drawn:?}, counted {:?}: {found:?}",
            start.elapsed()
        );
    }

    let pattern = regex::Regex::new("(?i)y").unwrap();
    let find = |line: &str| pattern.find_iter(line).map(|m| m.range()).collect();
    t.run("yes | head -c 100000000");
    std::thread::sleep(Duration::from_millis(300));
    let finder = t.finder();
    let (mut longest, mut done) = (Duration::ZERO, 0);
    let flood = Instant::now();
    while flood.elapsed() < Duration::from_secs(2) && !t.at_prompt() {
        let start = Instant::now();
        t.screen_with(Some(&find));
        longest = longest.max(start.elapsed());
        finder.count(&find);
        done += 1;
    }
    let running = !t.at_prompt();
    let start = Instant::now();
    t.write(b"\x03");
    while !t.at_prompt() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(1));
    }
    println!(
        "flood: {done} counts, longest screen {longest:?}; Ctrl C {:?} (still running: {running})",
        start.elapsed()
    );
}

#[test]
fn a_new_palette_recolours_the_screen_and_the_answers() {
    // Asks for the background once `x` is typed, and shows the answer.
    let t = sh(
        "stty raw -echo; printf '\\033[31mr'; head -c 1 >/dev/null; printf '\\033]11;?\\007'; \
         head -c 24 | tr -d '\\033\\007'; sleep 5",
    );
    wait_text(&t, "r");
    let mut new = palette();
    new.ansi[1] = Rgb::new(1, 2, 3);
    new.background = Rgb::new(0x11, 0x22, 0x33);
    t.set_palette(new);
    assert_eq!(t.screen().rows[0][0].fg, Rgb::new(1, 2, 3));
    t.write(b"x");
    wait_text(&t, "rgb:1111/2222/3333");
}

#[test]
fn a_tap_gets_every_byte_whatever_the_screen_keeps() {
    let (tap, reader) = output_tap();
    let mut command = cmd(
        "/bin/sh",
        &[
            "-c",
            "i=0; while [ $i -lt 12000 ]; do echo line $i; i=$((i+1)); done",
        ],
    );
    command.tap = Some(tap);
    let t = spawn(command);
    let mut bytes = Vec::new();
    while let Some(output) = reader.read() {
        assert!(!output.gap);
        bytes.extend(output.bytes);
    }
    let text = String::from_utf8(bytes).unwrap();
    assert_eq!(text.lines().count(), 12_000, "more than the history holds");
    assert!(text.starts_with("line 0\r\n") && text.ends_with("line 11999\r\n"));
    drop(t);
}

#[test]
fn a_tap_ends_when_the_program_does_not_start() {
    let (tap, reader) = output_tap();
    let mut command = cmd("/nowhere/program", &[]);
    command.tap = Some(tap);
    assert!(Terminal::spawn(command, TerminalSize::default(), palette(), Arc::new(|| {})).is_err());
    assert_eq!(reader.read(), None);
}
