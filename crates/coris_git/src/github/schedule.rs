//! When a pull request is read again (research R10).

use super::Trouble;

const SECOND: u64 = 1_000;
const MINUTE: u64 = 60 * SECOND;

/// While checks run and Coris is in use.
const RUNNING: u64 = 30 * SECOND;
const QUIET: u64 = 5 * MINUTE;
/// GitHub is still working out whether it can be merged.
const UNKNOWN: u64 = 5 * SECOND;
const UNKNOWN_TIMES: u8 = 3;
const LONGEST: u64 = 30 * MINUTE;

/// The reads of one thing. Times are Unix milliseconds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schedule {
    last: Option<u64>,
    /// Failed reads since the last that worked.
    failures: u32,
    /// GitHub asked to wait until then.
    until: Option<u64>,
    /// Something happened: read at once.
    now: bool,
    unknown: u8,
}

impl Schedule {
    /// When the next read is due.
    pub fn due(&self, in_use: bool, running: bool) -> u64 {
        let Some(last) = self.last else {
            return 0;
        };
        if let Some(until) = self.until {
            return until;
        }
        if self.now {
            return 0;
        }
        last + if self.failures > 0 {
            MINUTE
                .saturating_mul(1 << (self.failures - 1).min(6))
                .min(LONGEST)
        } else if self.unknown > 0 && self.unknown <= UNKNOWN_TIMES {
            UNKNOWN
        } else if in_use && running {
            RUNNING
        } else {
            QUIET
        }
    }

    /// A read ended at `now`. `unknown`: it brought no word on merging yet.
    pub fn read(&mut self, now: u64, result: Result<bool, &Trouble>) {
        self.last = Some(now);
        self.now = false;
        self.until = None;
        match result {
            Ok(unknown) => {
                self.failures = 0;
                self.unknown = if unknown {
                    self.unknown.saturating_add(1)
                } else {
                    0
                };
            }
            Err(trouble) => {
                self.failures += 1;
                if let Trouble::Limit { until } = trouble {
                    self.until = until.filter(|until| *until > now);
                }
            }
        }
    }

    /// The branch moved, or the user asked. Only a limit still holds.
    pub fn moved(&mut self) {
        self.now = true;
        self.unknown = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_read_follows_what_the_last_one_said() {
        let mut s = Schedule::default();
        assert_eq!(s.due(false, false), 0);
        s.read(1_000, Ok(false));
        assert_eq!(s.due(true, true), 31_000);
        assert_eq!(s.due(true, false), 301_000);
        assert_eq!(s.due(false, true), 301_000);
        s.moved();
        assert_eq!(s.due(false, false), 0);
        s.read(1_000, Ok(false));
        assert_eq!(s.due(false, false), 301_000);
    }

    #[test]
    fn a_state_not_worked_out_is_asked_for_three_times() {
        let mut s = Schedule::default();
        for _ in 0..3 {
            s.read(0, Ok(true));
            assert_eq!(s.due(true, false), 5_000);
        }
        s.read(0, Ok(true));
        assert_eq!(s.due(true, false), 300_000);
    }

    #[test]
    fn failures_wait_longer_each_time_up_to_half_an_hour() {
        let mut s = Schedule::default();
        for minutes in [1, 2, 4, 8, 16, 30, 30, 30] {
            s.read(0, Err(&Trouble::Offline));
            assert_eq!(s.due(true, true), minutes * 60_000);
        }
        s.moved();
        assert_eq!(s.due(true, true), 0);
        s.read(0, Ok(false));
        assert_eq!(s.due(true, true), 30_000);
    }

    #[test]
    fn a_limit_holds_even_when_the_branch_moves() {
        let mut s = Schedule::default();
        let limit = Trouble::Limit {
            until: Some(900_000),
        };
        s.read(10_000, Err(&limit));
        s.moved();
        assert_eq!(s.due(true, true), 900_000);
        // One that is over already is a failure as any other.
        s.read(1_000_000, Err(&limit));
        assert!(s.due(true, true) > 1_000_000);
    }

    /// SC-003: ten sessions whose checks run all the time stay under a tenth
    /// of 5,000 points. A request costs one, reads five pull requests, and
    /// ten branches are looked up in one.
    #[test]
    fn ten_sessions_for_an_hour_stay_under_a_tenth_of_the_limit() {
        let (mut read, mut find) = (Schedule::default(), Schedule::default());
        let mut points = 0;
        for now in (0..3_600_000).step_by(1_000) {
            if read.due(true, true) <= now {
                read.read(now, Ok(false));
                points += 2;
            }
            if find.due(true, false) <= now {
                find.read(now, Ok(false));
                points += 1;
            }
        }
        assert!((200..500).contains(&points), "{points}");
    }
}
