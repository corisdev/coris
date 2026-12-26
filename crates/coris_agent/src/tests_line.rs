//! The line under a turn that tells of the tests Coris ran after it
//! (`specs/082-tests-after-turn`): its states and all its words. The agent
//! never reads it (FR-011).

use serde::{Deserialize, Serialize};

/// Packages that a line names; of more it only says how many.
const NAMES: usize = 5;
const DOT: &str = " \u{b7} ";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestsLine {
    /// Unix milliseconds when it was made. No other line of the session has
    /// it.
    pub id: u64,
    /// The packages whose tests ran, or the folder when all did.
    pub what: Vec<String>,
    pub state: TestsState,
    /// What else there is to say: "without unsaved changes".
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestsState {
    Waiting {
        /// For another session's turn in the same files, else for a run.
        turn: bool,
    },
    Running {
        /// Unix milliseconds.
        since: u64,
    },
    Done {
        passed: usize,
        failed: usize,
        skipped: usize,
        ms: u64,
        /// Unix milliseconds of its end.
        at: u64,
    },
    DidNotBuild,
    /// Vitest and Jest build nothing.
    DidNotStart,
    Stopped {
        why: TestsStopped,
        passed: usize,
    },
    /// No test ran, and why.
    NotRun(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestsStopped {
    ByUser,
    NewTurn,
    /// Tests that never end.
    TooLong,
    /// Coris was closed, or the session.
    Closed,
}

/// How a part of the words is meant, for its color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Bad,
    Muted,
}

/// "12s", "1m 4s".
fn time(ms: u64) -> String {
    match ms / 1000 {
        secs @ 0..60 => format!("{secs}s"),
        secs => format!("{}m {}s", secs / 60, secs % 60),
    }
}

impl TestsLine {
    pub fn is_open(&self) -> bool {
        matches!(
            self.state,
            TestsState::Waiting { .. } | TestsState::Running { .. }
        )
    }

    /// "api", "api, core", "7 packages".
    pub fn names(&self) -> String {
        match self.what.len() {
            0..=NAMES => self.what.join(", "),
            n => format!("{n} packages"),
        }
    }

    /// The names that [`names`](Self::names) left out, for a tooltip.
    pub fn all_names(&self) -> Option<String> {
        (self.what.len() > NAMES).then(|| self.what.join(", "))
    }

    /// The words, a part for each tone. `now` is Unix milliseconds.
    pub fn parts(&self, now: u64) -> Vec<(String, Tone)> {
        let tests = || (format!("Tests of {}", self.names()), Tone::Plain);
        let plain = |text: &str| vec![(text.to_owned(), Tone::Plain)];
        let mut parts = match &self.state {
            TestsState::Waiting { turn: false } => plain("Tests wait for another run"),
            TestsState::Waiting { turn: true } => plain("Tests wait for another turn"),
            TestsState::Running { since } => vec![
                (
                    format!("Running tests of {}\u{2026}", self.names()),
                    Tone::Plain,
                ),
                (
                    format!(" {}", time(now.saturating_sub(*since))),
                    Tone::Muted,
                ),
            ],
            TestsState::Done {
                passed,
                failed,
                skipped,
                ms,
                ..
            } => {
                let counts = [
                    (*passed, "passed", Tone::Good),
                    (*failed, "failed", Tone::Bad),
                    (*skipped, "skipped", Tone::Muted),
                ];
                let mut parts = vec![tests()];
                for (n, word, tone) in counts.into_iter().filter(|(n, ..)| *n > 0) {
                    parts.push((DOT.into(), Tone::Muted));
                    parts.push((format!("{n} {word}"), tone));
                }
                if parts.len() == 1 {
                    parts.push((format!("{DOT}no test ran"), Tone::Muted));
                }
                parts.push((format!("{DOT}{}", time(*ms)), Tone::Muted));
                parts
            }
            TestsState::DidNotBuild | TestsState::DidNotStart => {
                let what = match self.state {
                    TestsState::DidNotBuild => "did not build",
                    _ => "did not start",
                };
                vec![tests(), (DOT.into(), Tone::Muted), (what.into(), Tone::Bad)]
            }
            TestsState::Stopped { why, passed } => {
                let mut parts = plain(match why {
                    TestsStopped::ByUser => "Tests stopped",
                    TestsStopped::NewTurn => "Stopped: a new turn started",
                    TestsStopped::TooLong => "Stopped after 10 minutes",
                    TestsStopped::Closed => "Tests stopped: the session was closed",
                });
                if *passed > 0 && *why == TestsStopped::ByUser {
                    parts.push((format!("{DOT}{passed} passed before"), Tone::Muted));
                }
                parts
            }
            TestsState::NotRun(why) => plain(why),
        };
        for note in &self.notes {
            parts.push((format!("{DOT}{note}"), Tone::Muted));
        }
        parts
    }

    pub fn text(&self, now: u64) -> String {
        self.parts(now).into_iter().map(|(text, _)| text).collect()
    }

    /// What the session's row says until its next turn (US1.5).
    pub fn row_note(&self) -> Option<(String, Tone)> {
        match self.state {
            TestsState::Waiting { .. } => Some(("Tests wait".into(), Tone::Muted)),
            TestsState::Running { .. } => Some(("Testing\u{2026}".into(), Tone::Plain)),
            TestsState::Done { failed: 1, .. } => Some(("1 test failed".into(), Tone::Bad)),
            TestsState::Done { failed, .. } if failed > 0 => {
                Some((format!("{failed} tests failed"), Tone::Bad))
            }
            TestsState::DidNotBuild => Some(("Tests did not build".into(), Tone::Bad)),
            TestsState::DidNotStart => Some(("Tests did not start".into(), Tone::Bad)),
            _ => None,
        }
    }

    /// Nothing of it goes on after a restart.
    pub(crate) fn close(&mut self) {
        self.state = TestsState::Stopped {
            why: TestsStopped::Closed,
            passed: 0,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(state: TestsState) -> TestsLine {
        TestsLine {
            id: 1,
            what: vec!["api".into()],
            state,
            notes: Vec::new(),
        }
    }

    fn done(passed: usize, failed: usize, skipped: usize) -> TestsState {
        TestsState::Done {
            passed,
            failed,
            skipped,
            ms: 12_400,
            at: 0,
        }
    }

    #[test]
    fn each_state_has_its_words() {
        let stopped = |why, passed| TestsState::Stopped { why, passed };
        for (state, text) in [
            (
                TestsState::Waiting { turn: false },
                "Tests wait for another run",
            ),
            (
                TestsState::Waiting { turn: true },
                "Tests wait for another turn",
            ),
            (
                TestsState::Running { since: 1_000 },
                "Running tests of api\u{2026} 1m 4s",
            ),
            (
                done(41, 2, 0),
                "Tests of api \u{b7} 41 passed \u{b7} 2 failed \u{b7} 12s",
            ),
            (
                done(43, 0, 1),
                "Tests of api \u{b7} 43 passed \u{b7} 1 skipped \u{b7} 12s",
            ),
            (done(0, 0, 0), "Tests of api \u{b7} no test ran \u{b7} 12s"),
            (TestsState::DidNotBuild, "Tests of api \u{b7} did not build"),
            (TestsState::DidNotStart, "Tests of api \u{b7} did not start"),
            (
                stopped(TestsStopped::ByUser, 20),
                "Tests stopped \u{b7} 20 passed before",
            ),
            (stopped(TestsStopped::ByUser, 0), "Tests stopped"),
            (
                stopped(TestsStopped::NewTurn, 20),
                "Stopped: a new turn started",
            ),
            (
                stopped(TestsStopped::TooLong, 20),
                "Stopped after 10 minutes",
            ),
            (
                stopped(TestsStopped::Closed, 0),
                "Tests stopped: the session was closed",
            ),
            (
                TestsState::NotRun("Vitest is not installed in web".into()),
                "Vitest is not installed in web",
            ),
        ] {
            assert_eq!(line(state).text(65_999), text);
        }
    }

    #[test]
    fn more_than_five_packages_are_counted() {
        let mut line = line(done(212, 0, 0));
        line.what = (1..=5).map(|n| format!("p{n}")).collect();
        assert_eq!(line.names(), "p1, p2, p3, p4, p5");
        assert_eq!(line.all_names(), None);
        line.what.push("p6".into());
        assert!(line.text(0).starts_with("Tests of 6 packages \u{b7} 212"));
        assert_eq!(line.all_names().as_deref(), Some("p1, p2, p3, p4, p5, p6"));
    }

    #[test]
    fn a_note_comes_last() {
        let mut line = line(done(43, 0, 0));
        line.notes.push("without unsaved changes".into());
        assert_eq!(
            line.text(0),
            "Tests of api \u{b7} 43 passed \u{b7} 12s \u{b7} without unsaved changes"
        );
    }

    #[test]
    fn the_row_tells_what_goes_on_and_what_failed() {
        let note = |state| line(state).row_note().map(|(text, _)| text);
        let running = TestsState::Running { since: 0 };
        assert_eq!(note(running).as_deref(), Some("Testing\u{2026}"));
        let waiting = TestsState::Waiting { turn: true };
        assert_eq!(note(waiting).as_deref(), Some("Tests wait"));
        assert_eq!(note(done(1, 1, 0)).as_deref(), Some("1 test failed"));
        assert_eq!(note(done(1, 2, 0)).as_deref(), Some("2 tests failed"));
        assert_eq!(
            note(TestsState::DidNotBuild).as_deref(),
            Some("Tests did not build")
        );
        assert_eq!(note(done(3, 0, 1)), None);
    }
}
