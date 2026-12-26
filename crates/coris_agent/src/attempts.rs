//! One task started with several agents (`066`): the attempts' letters and
//! branches, and what Compare shows of each. Pure: the UI reads the diffs
//! and the runs and hands them here.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Entry, SessionUsage, TestsState, ToolStatus};

/// The most attempts of one task.
pub const MAX_ATTEMPTS: usize = 4;

/// A session that is one attempt of a task, saved with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptOf {
    /// The group's id, the same for all its attempts.
    pub group: String,
    /// `A` to `D`.
    pub letter: char,
    /// The commit every attempt started from: Compare's base.
    pub base: String,
}

/// `A`, `B`, `C`, `D`.
pub fn letter(index: usize) -> char {
    (b'A' + index.min(25) as u8) as char
}

/// The branches of `count` attempts (spec Assumptions): the first as typed,
/// then `-b`, `-c`, `-d`; a taken name gets a number as any new branch.
pub fn attempt_branches(first: &str, count: usize, taken: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in 0..count {
        let base = if i == 0 {
            first.to_owned()
        } else {
            format!("{first}-{}", letter(i).to_ascii_lowercase())
        };
        let free = |name: &str| !taken(name) && !out.iter().any(|o| o == name);
        let name = if (i == 0 && !taken(&base)) || (i > 0 && free(&base)) {
            base
        } else {
            (2..)
                .map(|n| format!("{base}-{n}"))
                .find(|b| free(b))
                .expect("some number is free")
        };
        out.push(name);
    }
    out
}

/// The attempt's working time: its turns' durations added (spec
/// Assumptions).
pub fn working_secs(entries: &[Entry]) -> u64 {
    entries
        .iter()
        .filter_map(|e| match e {
            Entry::TurnEnd { record, .. } => Some(record.duration_ms()),
            _ => None,
        })
        .sum::<u64>()
        / 1000
}

/// "61k" of the tokens the agent reported; `None` when it reported none
/// (FR-007: never estimated).
pub fn tokens_text(usage: &SessionUsage) -> Option<String> {
    let total = usage
        .session_tokens
        .map(|t| t.input + t.output)
        .or(usage.tokens.map(|(i, o)| i + o))?;
    Some(match total {
        0..1000 => total.to_string(),
        1000..1_000_000 => format!("{}k", (total + 500) / 1000),
        _ => format!("{:.1}M", total as f64 / 1_000_000.),
    })
}

/// A test run's counts, as its output gives them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TestCounts {
    pub passed: u32,
    pub failed: u32,
}

impl TestCounts {
    /// "12 passed", "11 passed, 1 failed".
    pub fn text(self) -> String {
        if self.failed == 0 {
            format!("{} passed", self.passed)
        } else if self.passed == 0 {
            format!("{} failed", self.failed)
        } else {
            format!("{} passed, {} failed", self.passed, self.failed)
        }
    }
}

/// The last test run an attempt's agent made, or Coris after a turn: when it ended, and its
/// counts when the output gives them, else whether it passed
/// (clarification: "the last test run Coris saw").
pub fn last_agent_test(entries: &[Entry]) -> Option<(u64, Result<TestCounts, bool>)> {
    entries.iter().rev().find_map(|e| match e {
        Entry::Tool(call)
            if call.command.as_deref().is_some_and(is_test_command)
                && matches!(call.status, ToolStatus::Completed | ToolStatus::Failed) =>
        {
            let result =
                test_counts(&call.output.join("\n")).ok_or(call.status == ToolStatus::Completed);
            Some((call.ended_at.unwrap_or(call.started_at), result))
        }
        // Those that Coris ran after a turn (`082` US3.3).
        Entry::Tests(line) => match line.state {
            TestsState::Done {
                passed, failed, at, ..
            } => Some((
                at,
                Ok(TestCounts {
                    passed: passed as u32,
                    failed: failed as u32,
                }),
            )),
            TestsState::DidNotBuild | TestsState::DidNotStart => Some((line.id, Err(false))),
            _ => None,
        },
        _ => None,
    })
}

/// Whether a command runs tests, for the agent's own runs (clarification).
pub fn is_test_command(command: &str) -> bool {
    command.split_whitespace().any(|w| {
        matches!(
            w,
            "test" | "tests" | "pytest" | "jest" | "vitest" | "nextest" | "rspec"
        )
    })
}

/// The counts in a test run's output: the last line naming passed or
/// failed tests (`cargo test`, pytest, Jest, Vitest, Go). `None` when
/// none does.
pub fn test_counts(output: &str) -> Option<TestCounts> {
    output.lines().rev().find_map(|line| {
        let lower = line.to_lowercase();
        if !lower.contains("passed") && !lower.contains("failed") && !lower.contains("pass") {
            return None;
        }
        let words: Vec<&str> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let mut counts = TestCounts::default();
        let mut found = false;
        for pair in words.windows(2) {
            let Ok(n) = pair[0].parse::<u32>() else {
                continue;
            };
            match pair[1] {
                "passed" | "passing" => {
                    counts.passed = n;
                    found = true;
                }
                "failed" | "failing" => {
                    counts.failed = n;
                    found = true;
                }
                _ => {}
            }
        }
        found.then_some(counts)
    })
}

/// How one attempt changed one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileSize {
    New(usize),
    Changed { added: usize, removed: usize },
    Deleted,
}

impl FileSize {
    /// "+5 −2", "new", "deleted".
    pub fn text(self) -> String {
        match self {
            FileSize::New(_) => "new".into(),
            FileSize::Deleted => "deleted".into(),
            FileSize::Changed { added, removed } => format!("+{added} \u{2212}{removed}"),
        }
    }
}

/// One row of Compare's files: the path and, per attempt, its change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub path: PathBuf,
    pub sizes: Vec<Option<FileSize>>,
}

/// Every file any attempt touched, sorted, with each attempt's change.
pub fn file_rows(attempts: &[Vec<(PathBuf, FileSize)>]) -> Vec<FileRow> {
    let mut rows: BTreeMap<PathBuf, Vec<Option<FileSize>>> = BTreeMap::new();
    for (i, files) in attempts.iter().enumerate() {
        for (path, size) in files {
            rows.entry(path.clone())
                .or_insert_with(|| vec![None; attempts.len()])[i] = Some(*size);
        }
    }
    rows.into_iter()
        .map(|(path, sizes)| FileRow { path, sizes })
        .collect()
}

/// "+51 −0 · 3 files".
pub fn changes_text(files: &[(PathBuf, FileSize)]) -> String {
    let (added, removed) = files.iter().fold((0, 0), |(a, r), (_, size)| match size {
        FileSize::New(n) => (a + n, r),
        FileSize::Changed { added, removed } => (a + added, r + removed),
        FileSize::Deleted => (a, r),
    });
    let n = files.len();
    format!(
        "+{added} \u{2212}{removed} \u{b7} {n} file{}",
        if n == 1 { "" } else { "s" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_follow_the_first_with_letters_and_numbers_on_a_clash() {
        let none = |_: &str| false;
        assert_eq!(
            attempt_branches("agent/refund", 3, &none),
            ["agent/refund", "agent/refund-b", "agent/refund-c"]
        );
        let taken = |b: &str| b == "agent/refund-b";
        assert_eq!(
            attempt_branches("agent/refund", 2, &taken),
            ["agent/refund", "agent/refund-b-2"]
        );
        assert_eq!(letter(0), 'A');
        assert_eq!(letter(3), 'D');
    }

    #[test]
    fn test_counts_read_the_usual_runners() {
        let cargo = "running 12 tests\ntest result: FAILED. 11 passed; 1 failed; 0 ignored";
        assert_eq!(
            test_counts(cargo),
            Some(TestCounts {
                passed: 11,
                failed: 1
            })
        );
        let pytest = "===== 12 passed in 0.31s =====";
        assert_eq!(test_counts(pytest).unwrap().text(), "12 passed");
        let jest = "Tests:       1 failed, 11 passed, 12 total";
        assert_eq!(test_counts(jest).unwrap().text(), "11 passed, 1 failed");
        assert_eq!(test_counts("Compiling foo\nFinished"), None);
        assert!(is_test_command("cargo test -p api"));
        assert!(is_test_command("pnpm vitest run"));
        assert!(!is_test_command("cargo build"));
    }

    #[test]
    fn the_last_test_run_of_the_agent_is_read_from_its_tool_calls() {
        let call = |command: &str, output: &str, status, at| {
            Entry::Tool(crate::ToolCall {
                id: String::new(),
                kind: crate::ToolKind::Run,
                title: String::new(),
                status,
                locations: Vec::new(),
                line: None,
                command: Some(command.into()),
                output: vec![output.into()],
                diffs: Vec::new(),
                added: 0,
                removed: 0,
                started_at: at,
                ended_at: Some(at + 1),
                subagent: None,
                parent: None,
                mcp: None,
                pictures: vec![],
            })
        };
        assert_eq!(last_agent_test(&[]), None);
        let entries = [
            call(
                "cargo test",
                "test result: ok. 12 passed; 0 failed",
                ToolStatus::Completed,
                1,
            ),
            call("cargo build", "Finished", ToolStatus::Completed, 5),
        ];
        assert_eq!(
            last_agent_test(&entries),
            Some((
                2,
                Ok(TestCounts {
                    passed: 12,
                    failed: 0
                })
            ))
        );
        let entries = [call("npm test", "boom", ToolStatus::Failed, 7)];
        assert_eq!(last_agent_test(&entries), Some((8, Err(false))));
        // `082` US3.3: the run after the turn is a later one.
        let line = |state| {
            Entry::Tests(crate::TestsLine {
                id: 9,
                what: vec!["api".into()],
                state,
                notes: Vec::new(),
            })
        };
        let mut entries = entries.to_vec();
        entries.push(line(TestsState::Done {
            passed: 41,
            failed: 2,
            skipped: 0,
            ms: 12_000,
            at: 30,
        }));
        let counts = TestCounts {
            passed: 41,
            failed: 2,
        };
        assert_eq!(last_agent_test(&entries), Some((30, Ok(counts))));
        // One that waits or was stopped tells nothing.
        entries.push(line(TestsState::Waiting { turn: false }));
        assert_eq!(last_agent_test(&entries), Some((30, Ok(counts))));
        entries.push(line(TestsState::DidNotBuild));
        assert_eq!(last_agent_test(&entries), Some((9, Err(false))));
    }

    #[test]
    fn tokens_are_only_what_the_agent_reported() {
        let mut usage = SessionUsage::default();
        assert_eq!(tokens_text(&usage), None);
        usage.tokens = Some((60_000, 1_200));
        assert_eq!(tokens_text(&usage).as_deref(), Some("61k"));
    }

    #[test]
    fn file_rows_list_every_file_with_each_attempts_change() {
        let a = vec![
            (
                PathBuf::from("src/a.rs"),
                FileSize::Changed {
                    added: 5,
                    removed: 0,
                },
            ),
            (PathBuf::from("src/new.rs"), FileSize::New(40)),
        ];
        let b = vec![(
            PathBuf::from("src/a.rs"),
            FileSize::Changed {
                added: 2,
                removed: 8,
            },
        )];
        let rows = file_rows(&[a.clone(), b]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].path, PathBuf::from("src/a.rs"));
        assert_eq!(rows[0].sizes[1].unwrap().text(), "+2 \u{2212}8");
        assert_eq!(rows[1].sizes, vec![Some(FileSize::New(40)), None]);
        assert_eq!(changes_text(&a), "+45 \u{2212}0 \u{b7} 2 files");
    }
}
