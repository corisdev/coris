//! The emulator's event listener and the threads around one PTY.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb};
use portable_pty::Child;

use crate::screen::Palette;
use crate::{ExitState, OutputTap, TerminalSize, find};

pub(crate) type Notify = Arc<dyn Fn() + Send + Sync>;

/// How long an exit waits for the last output. A program left in the
/// background may keep the terminal open for as long as it runs.
const LAST_OUTPUT: Duration = Duration::from_millis(500);

/// Receives what the emulator cannot handle by itself.
#[derive(Clone)]
pub(crate) struct Listener {
    pub(crate) writer: Sender<Vec<u8>>,
    pub(crate) palette: Arc<Mutex<Palette>>,
    pub(crate) size: Arc<Mutex<TerminalSize>>,
    pub(crate) clipboard: Arc<Mutex<Option<String>>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            // Replies to queries from the program (cursor position, device
            // attributes, ...).
            Event::PtyWrite(text) => {
                let _ = self.writer.send(text.into_bytes());
            }
            Event::ColorRequest(index, format) => {
                let palette = self.palette.lock().unwrap_or_else(|e| e.into_inner());
                let c = palette.by_index(index);
                let reply = format(VteRgb {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                });
                let _ = self.writer.send(reply.into_bytes());
            }
            Event::TextAreaSizeRequest(format) => {
                let s = *self.size.lock().unwrap_or_else(|e| e.into_inner());
                let reply = format(WindowSize {
                    num_lines: s.rows,
                    num_cols: s.cols,
                    cell_width: s.cell_width,
                    cell_height: s.cell_height,
                });
                let _ = self.writer.send(reply.into_bytes());
            }
            // A program may put text on the clipboard.
            Event::ClipboardStore(_, text) => {
                *self.clipboard.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
            }
            // A program must not read it (constitution III): no reply.
            Event::ClipboardLoad(..) => {}
            _ => {}
        }
    }
}

/// Reads the PTY, copies it to `tap`, feeds the emulator, and tells the view.
/// `_reading` closes when all output is read.
pub(crate) fn reader(
    mut source: Box<dyn Read + Send>,
    term: Arc<FairMutex<Term<Listener>>>,
    held: Arc<AtomicBool>,
    tap: Option<OutputTap>,
    notify: Notify,
    _reading: Sender<()>,
) {
    let mut parser: Processor = Processor::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match source.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if let Some(tap) = &tap {
                    tap.push(&buf[..n]);
                }
                {
                    let mut term = term.lock();
                    let held = held.load(Ordering::Relaxed);
                    let before = held.then(|| find::anchor(&term)).flatten();
                    parser.advance(&mut *term, &buf[..n]);
                    find::hold(&mut term, before);
                }
                notify();
            }
        }
    }
    drop(tap);
    notify();
}

/// Writes whatever is queued, so a program that stops reading input never
/// blocks the window.
pub(crate) fn writer(mut sink: Box<dyn Write + Send>, queue: Receiver<Vec<u8>>) {
    for bytes in queue {
        if sink.write_all(&bytes).is_err() || sink.flush().is_err() {
            break;
        }
    }
}

/// Waits for the child and records how it ended, once `reading` closes:
/// whoever sees the exit finds the last output on the screen.
pub(crate) fn waiter(
    mut child: Box<dyn Child + Send + Sync>,
    exit: Arc<Mutex<Option<ExitState>>>,
    notify: Notify,
    reading: Receiver<()>,
) {
    let state = match child.wait() {
        Ok(status) => match status.signal() {
            Some(signal) => ExitState::Signal(signal.to_string()),
            None => ExitState::Code(status.exit_code() as i32),
        },
        Err(_) => ExitState::Code(-1),
    };
    let _ = reading.recv_timeout(LAST_OUTPUT);
    *exit.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    notify();
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::mpsc;
    use std::time::Instant;

    use super::*;

    /// Runs `waiter` on a program that ends at once.
    fn wait_for_true(reading: Receiver<()>) -> Receiver<ExitState> {
        let child = std::process::Command::new("true").spawn().unwrap();
        let exit = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let seen = exit.clone();
        let notify: Notify = Arc::new(move || {
            let _ = tx.send(seen.lock().unwrap().clone().unwrap());
        });
        std::thread::spawn(move || waiter(Box::new(child), exit, notify, reading));
        rx
    }

    #[test]
    fn an_exit_is_told_after_the_last_output() {
        let (reading, rx) = mpsc::channel();
        let exit = wait_for_true(rx);
        assert!(exit.recv_timeout(LAST_OUTPUT / 2).is_err(), "still reading");
        drop(reading);
        assert_eq!(
            exit.recv_timeout(Duration::from_secs(5)),
            Ok(ExitState::Code(0))
        );
    }

    #[test]
    fn an_exit_is_told_while_a_background_program_keeps_the_terminal() {
        let (_reading, rx) = mpsc::channel();
        let started = Instant::now();
        let exit = wait_for_true(rx);
        assert_eq!(
            exit.recv_timeout(Duration::from_secs(5)),
            Ok(ExitState::Code(0))
        );
        assert!(started.elapsed() >= LAST_OUTPUT);
    }
}
