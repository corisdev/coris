//! Embedded terminal: a PTY plus terminal emulation.
//!
//! Used for ordinary shells and for running agent CLIs (`claude`, `codex`)
//! directly. Built on `portable-pty` and `alacritty_terminal`; arrives with
//! milestone M3.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    pub rows: u16,
    pub cols: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self { rows: 24, cols: 80 }
    }
}

/// What to run in a new terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpawnCommand {
    /// Program to run; `None` runs the user's login shell.
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("failed to spawn `{program}`: {message}")]
    Spawn { program: String, message: String },
    #[error("terminal I/O: {0}")]
    Io(#[from] std::io::Error),
}

/// A running pseudo-terminal.
pub trait Pty: Send {
    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError>;
    fn resize(&mut self, size: TerminalSize) -> Result<(), TerminalError>;
    /// Exit code once the child has exited.
    fn try_wait(&mut self) -> Result<Option<i32>, TerminalError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pty_is_object_safe() {
        fn _takes(_: &dyn Pty) {}
    }
}
