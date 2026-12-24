//! A copy of what a program prints, byte for byte, for whoever reads its
//! output beside the screen (`specs/076-task-problems`, research R1). The
//! terminal never waits for the reader.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Output that waits to be read. What does not fit is left out.
const LIMIT: usize = 8 * 1024 * 1024;

#[derive(Default)]
struct State {
    waiting: Vec<u8>,
    /// Output was left out after `waiting`.
    gap: bool,
    /// The program's output has ended.
    ended: bool,
    /// Nobody reads any more.
    unread: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The end that [`crate::Terminal::spawn`] writes to. The output ends when
/// the last one is dropped, also when the program never started.
#[derive(Clone)]
pub struct OutputTap(Arc<Writer>);

struct Writer(Arc<Shared>);

impl Drop for Writer {
    fn drop(&mut self) {
        self.0.lock().ended = true;
        self.0.changed.notify_one();
    }
}

/// The end that reads. Dropping it stops the copying.
pub struct OutputReader(Arc<Shared>);

/// Some output, and whether what followed it was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub bytes: Vec<u8>,
    pub gap: bool,
}

/// Both ends of a copy: one for [`crate::SpawnCommand::tap`], one to read.
pub fn output_tap() -> (OutputTap, OutputReader) {
    let shared = Arc::new(Shared::default());
    (
        OutputTap(Arc::new(Writer(shared.clone()))),
        OutputReader(shared),
    )
}

impl OutputTap {
    pub(crate) fn push(&self, bytes: &[u8]) {
        let shared = &self.0.0;
        let mut state = shared.lock();
        if state.unread {
            return;
        }
        // Nothing is taken after a gap until the reader has seen it, or the
        // text on both sides would look like one.
        if state.gap || state.waiting.len() + bytes.len() > LIMIT {
            state.gap = true;
        } else {
            state.waiting.extend_from_slice(bytes);
        }
        drop(state);
        shared.changed.notify_one();
    }
}

impl std::fmt::Debug for OutputTap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutputTap")
    }
}

impl PartialEq for OutputTap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for OutputTap {}

impl OutputReader {
    /// Waits for more output; `None` once all of it was read.
    pub fn read(&self) -> Option<Output> {
        let mut state = self.0.lock();
        loop {
            if !state.waiting.is_empty() || state.gap {
                return Some(Output {
                    bytes: std::mem::take(&mut state.waiting),
                    gap: std::mem::take(&mut state.gap),
                });
            }
            if state.ended {
                return None;
            }
            state = (self.0.changed.wait(state)).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for OutputReader {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.unread = true;
        state.waiting = Vec::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_pushed_is_read_once_and_then_it_ends() {
        let (tap, reader) = output_tap();
        tap.push(b"one ");
        tap.push(b"two");
        let output = reader.read().unwrap();
        assert_eq!(
            (output.bytes.as_slice(), output.gap),
            (&b"one two"[..], false)
        );
        let waiting = std::thread::spawn(move || (reader.read(), reader.read()));
        tap.push(b"three");
        drop(tap);
        let (more, end) = waiting.join().unwrap();
        assert_eq!(more.unwrap().bytes, b"three");
        assert_eq!(end, None);
    }

    #[test]
    fn a_slow_reader_loses_output_and_is_told() {
        let (tap, reader) = output_tap();
        let half = vec![b'x'; LIMIT / 2];
        for _ in 0..3 {
            tap.push(&half);
        }
        tap.push(b"small");
        let first = reader.read().unwrap();
        assert_eq!((first.bytes.len(), first.gap), (LIMIT, true));
        tap.push(b"after");
        let next = reader.read().unwrap();
        assert_eq!((next.bytes.as_slice(), next.gap), (&b"after"[..], false));
    }

    #[test]
    fn nothing_is_kept_when_nobody_reads() {
        let (tap, reader) = output_tap();
        drop(reader);
        tap.push(b"text");
        assert!(tap.0.0.lock().waiting.is_empty());
    }
}
