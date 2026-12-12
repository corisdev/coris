//! The emulator's event listener and the threads around one PTY.

use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::vte::ansi::{Processor, Rgb as VteRgb};
use portable_pty::Child;

use crate::screen::Palette;
use crate::{ExitState, TerminalSize};

pub(crate) type Notify = Arc<dyn Fn() + Send + Sync>;

/// Receives what the emulator cannot handle by itself.
#[derive(Clone)]
pub(crate) struct Listener {
    pub(crate) writer: Sender<Vec<u8>>,
    pub(crate) palette: Palette,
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
                let c = self.palette.by_index(index);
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

/// Reads the PTY, feeds the emulator, and tells the view.
pub(crate) fn reader(
    mut source: Box<dyn Read + Send>,
    term: Arc<FairMutex<Term<Listener>>>,
    notify: Notify,
) {
    let mut parser: Processor = Processor::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match source.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                {
                    let mut term = term.lock();
                    parser.advance(&mut *term, &buf[..n]);
                }
                notify();
            }
        }
    }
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

/// Waits for the child and records how it ended.
pub(crate) fn waiter(
    mut child: Box<dyn Child + Send + Sync>,
    exit: Arc<Mutex<Option<ExitState>>>,
    notify: Notify,
) {
    let state = match child.wait() {
        Ok(status) => match status.signal() {
            Some(signal) => ExitState::Signal(signal.to_string()),
            None => ExitState::Code(status.exit_code() as i32),
        },
        Err(_) => ExitState::Code(-1),
    };
    *exit.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
    notify();
}
