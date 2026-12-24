//! A program's output as lines of plain text, as it wrote them: colours and
//! titles are dropped, and a progress line that is written again counts as
//! its last state (`076` research R2).

/// What is looked at of one line. A longer one is cut.
const MAX_LINE: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Text,
    /// After ESC.
    Escape,
    /// After ESC and one of the characters that take one more.
    Skip,
    /// In `ESC [ …`.
    Control,
    /// In a title, a link's address or another string, until BEL or ESC \.
    String,
    StringEscape,
}

#[derive(Debug, Default)]
pub(super) struct Lines {
    line: Vec<u8>,
    state: State,
    /// The parameters of the control sequence.
    params: Vec<u8>,
    /// A carriage return came: what follows, if anything does, starts anew.
    returned: bool,
}

impl Lines {
    /// Reads `bytes`, cut anywhere, and gives each finished line to `line`.
    pub fn feed(&mut self, bytes: &[u8], mut line: impl FnMut(&str)) {
        for &b in bytes {
            match self.state {
                State::Text => match b {
                    b'\n' => self.end(&mut line),
                    b'\r' => self.returned = true,
                    0x1b => self.state = State::Escape,
                    0x08 => {
                        self.line.pop();
                    }
                    b'\t' | 0x20.. => {
                        if std::mem::take(&mut self.returned) {
                            self.line.clear();
                        }
                        if self.line.len() < MAX_LINE {
                            self.line.push(b);
                        }
                    }
                    _ => {}
                },
                State::Escape => {
                    self.state = match b {
                        b'[' => {
                            self.params.clear();
                            State::Control
                        }
                        b']' | b'P' | b'X' | b'^' | b'_' => State::String,
                        b' '..=b'/' => State::Skip,
                        _ => State::Text,
                    }
                }
                State::Skip => self.state = State::Text,
                State::Control => match b {
                    0x40..=0x7e => {
                        self.control(b);
                        self.state = State::Text;
                    }
                    // Broken off: the line goes on.
                    b'\n' => {
                        self.state = State::Text;
                        self.end(&mut line);
                    }
                    _ if self.params.len() < 32 => self.params.push(b),
                    _ => {}
                },
                State::String => match b {
                    0x07 => self.state = State::Text,
                    0x1b => self.state = State::StringEscape,
                    _ => {}
                },
                State::StringEscape => {
                    self.state = if b == b'\\' {
                        State::Text
                    } else {
                        State::String
                    }
                }
            }
        }
    }

    /// The last line, when the output ends without a line feed.
    pub fn finish(&mut self, mut line: impl FnMut(&str)) {
        if !self.line.is_empty() {
            self.end(&mut line);
        }
    }

    /// Output is missing here: what was read of a line is of no use.
    pub fn gap(&mut self) {
        *self = Self::default();
    }

    fn end(&mut self, line: &mut impl FnMut(&str)) {
        line(String::from_utf8_lossy(&self.line).trim_end());
        self.line.clear();
        self.returned = false;
    }

    /// The sequences that write a line again: erase it, go to its start.
    fn control(&mut self, end: u8) {
        match (end, self.params.as_slice()) {
            (b'K', b"2") => self.line.clear(),
            (b'K', b"" | b"0") if self.returned => self.line.clear(),
            (b'G', b"" | b"1") => self.returned = true,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(chunks: &[&[u8]]) -> Vec<String> {
        let mut lines = Lines::default();
        let mut out = Vec::new();
        for chunk in chunks {
            lines.feed(chunk, |l| out.push(l.to_owned()));
        }
        lines.finish(|l| out.push(l.to_owned()));
        out
    }

    #[test]
    fn colours_titles_and_links_are_dropped() {
        let text = b"\x1b[1m\x1b[31merror\x1b[0m: no\r\n\x1b]0;title\x07a\x1b]8;;http://x\x1b\\b\x1b]8;;\x1b\\c\n\x1b(Bd\n";
        assert_eq!(read(&[text]), ["error: no", "abc", "d"]);
    }

    #[test]
    fn a_line_written_again_is_its_last_state() {
        let cargo = b"  Building [=> ] 1/3\r\x1b[K\x1b[0merror: x\r\n";
        assert_eq!(read(&[cargo]), ["error: x"]);
        assert_eq!(read(&[b" 10%\r 50%\r100%\n"]), ["100%"]);
        assert_eq!(read(&[b"old\x1b[2K\x1b[1Gnew\n"]), ["new"]);
        // A return before the line feed ends the line and keeps it.
        assert_eq!(read(&[b"kept\r\nnext\r\r\n"]), ["kept", "next"]);
    }

    #[test]
    fn output_may_be_cut_anywhere() {
        let text = "\x1b[31mlỗi\x1b[0m: a\r\n\x1b]8;;u\x1b\\b\r\nlast".as_bytes();
        for at in 0..text.len() {
            assert_eq!(
                read(&[&text[..at], &text[at..]]),
                ["lỗi: a", "b", "last"],
                "{at}"
            );
        }
    }

    #[test]
    fn a_line_without_an_end_is_cut_and_a_gap_forgets_it() {
        let mut lines = Lines::default();
        let mut out = Vec::new();
        lines.feed(&vec![b'x'; MAX_LINE * 3], |_| panic!("not finished"));
        lines.feed(b"\nnext", |l| out.push(l.len()));
        assert_eq!(out, [MAX_LINE]);
        lines.gap();
        lines.feed(b" line\nwhole\n", |l| out.push(l.len()));
        assert_eq!(out, [MAX_LINE, 5, 5]);
    }
}
