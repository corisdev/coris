//! The end of a failed step's log (research R5).

use std::collections::VecDeque;
use std::io::{BufRead as _, BufReader, Read};

use serde_json::Value;

use super::{Check, Gh, PullRequest, Trouble};

const LINES: usize = 200;
/// Of one line; the rest of it is left out.
const LINE_CHARS: usize = 2_000;
/// Lines of later steps can follow in the same second.
const KEPT: usize = LINES * 2;

/// The last lines of what failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    pub step: Option<String>,
    pub lines: Vec<String>,
    /// There were more.
    pub cut: bool,
}

/// A step's name, and its start and end as GitHub writes them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    name: String,
    from: String,
    to: String,
}

impl Gh {
    /// The end of the log of `check`. A log that cannot be read is an error;
    /// a check of another service has none to ask for.
    pub fn log(&self, of: &PullRequest, check: &Check) -> Result<Log, Trouble> {
        let Some(job) = &check.log else {
            return Err(Trouble::Failed("This check has no log on GitHub".into()));
        };
        let path = format!("repos/{}/actions/jobs/{}", job.repo, job.id);
        let (steps, logs) = (path.clone(), format!("{path}/logs"));
        let step = self.rest(&of.host, &steps, |out| {
            failed_step(&serde_json::from_reader(out).unwrap_or(Value::Null))
        });
        // Without the step, the end of the whole log.
        let step = step.unwrap_or_default();
        let name = step.as_ref().map(|s| s.name.clone());
        let (lines, cut) = self.rest(&of.host, &logs, move |out| end_of(out, step.as_ref()))?;
        Ok(Log {
            step: name,
            lines,
            cut,
        })
    }
}

fn failed_step(job: &Value) -> Option<Step> {
    let steps = job["steps"].as_array()?;
    let failed = ["failure", "timed_out", "cancelled"];
    let step = failed
        .iter()
        .find_map(|c| steps.iter().find(|s| s["conclusion"] == **c))?;
    let text = |key: &str| step[key].as_str().map(str::to_owned);
    Some(Step {
        name: text("name")?,
        from: text("started_at")?,
        to: text("completed_at")?,
    })
}

/// The last lines `step` wrote, up to its error, without time stamps and
/// colours. Read as a stream: only the end is kept.
fn end_of(out: &mut dyn Read, step: Option<&Step>) -> (Vec<String>, bool) {
    let mut kept: VecDeque<(String, bool)> = VecDeque::new();
    let mut cut = false;
    let mut inside = step.is_none();
    let mut reader = BufReader::new(out);
    while let Some(line) = next_line(&mut reader) {
        let line = line.trim_start_matches('\u{feff}');
        let (time, text) = split_time(line);
        if let (Some(time), Some(step)) = (time, step) {
            // To the second, as the steps have it.
            let second = |t: &str| t.get(..19).unwrap_or(t).to_owned();
            let time = second(time);
            inside = second(&step.from) <= time && time <= second(&step.to);
        }
        if !inside || text.starts_with("##[endgroup]") {
            continue;
        }
        let error = text.starts_with("##[error]");
        if kept.len() == KEPT {
            kept.pop_front();
            cut = true;
        }
        kept.push_back((clean(text), error));
    }
    if let Some(last) = kept.iter().rposition(|(_, error)| *error) {
        kept.truncate(last + 1);
    }
    let over = kept.len().saturating_sub(LINES);
    let lines = kept.into_iter().skip(over).map(|(line, _)| line).collect();
    (lines, cut || over > 0)
}

/// The next line, of which no more than [`LINE_CHARS`] is kept in memory.
fn next_line(reader: &mut BufReader<&mut dyn Read>) -> Option<String> {
    let mut line = Vec::new();
    let mut any = false;
    loop {
        let bytes = reader.fill_buf().ok()?;
        if bytes.is_empty() {
            break;
        }
        any = true;
        let end = bytes.iter().position(|b| *b == b'\n');
        let part = &bytes[..end.unwrap_or(bytes.len())];
        // Room for characters of four bytes and for colours.
        let room = (LINE_CHARS * 4).saturating_sub(line.len());
        line.extend_from_slice(&part[..part.len().min(room)]);
        let read = end.map_or(bytes.len(), |e| e + 1);
        reader.consume(read);
        if end.is_some() {
            break;
        }
    }
    any.then(|| {
        let text = String::from_utf8_lossy(&line);
        text.trim_end_matches(['\r', '\u{fffd}']).to_owned()
    })
}

/// `2026-12-02T18:44:07.8942060Z text`.
fn split_time(line: &str) -> (Option<&str>, &str) {
    let Some((time, text)) = line.split_once(' ') else {
        let alone = is_time(line);
        return (alone.then_some(line), if alone { "" } else { line });
    };
    if is_time(time) {
        (Some(time), text)
    } else {
        (None, line)
    }
}

fn is_time(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() >= 20
        && b.is_ascii()
        && b[4] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b.ends_with(b"Z")
}

/// Without colours, control characters and the runner's marks.
fn clean(text: &str) -> String {
    let (text, error) = match text.strip_prefix("##[") {
        Some(rest) => match rest.split_once(']') {
            Some((mark, rest)) => (rest, mark == "error"),
            None => (text, false),
        },
        None => (text, false),
    };
    let mut out = String::new();
    if error {
        out.push_str("Error: ");
    }
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: up to its final byte.
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                // OSC: up to BEL or ST.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    if out.chars().count() > LINE_CHARS {
        out = out.chars().take(LINE_CHARS).collect();
        out.push('\u{2026}');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(from: &str, to: &str) -> Step {
        Step {
            name: "Run tests".into(),
            from: format!("2026-12-02T18:{from}Z"),
            to: format!("2026-12-02T18:{to}Z"),
        }
    }

    fn end(text: &str, step: Option<&Step>) -> (Vec<String>, bool) {
        end_of(&mut text.as_bytes(), step)
    }

    #[test]
    fn only_the_failed_step_up_to_its_error() {
        let log = "\u{feff}2026-12-02T18:43:10.1Z earlier step\n\
            2026-12-02T18:43:11.0000000Z ##[group]Run cargo test\n\
            2026-12-02T18:43:11.1000000Z ##[endgroup]\n\
            2026-12-02T18:43:59.6059852Z \u{1b}[31mleft: 400\u{1b}[0m\r\n\
            continued\n\
            2026-12-02T18:44:07.8942060Z ##[error]Process completed with exit code 1.\n\
            2026-12-02T18:44:07.9128023Z Post job cleanup.\n\
            2026-12-02T18:44:09.0Z later step\n";
        assert_eq!(
            end(log, Some(&step("43:11", "44:07"))),
            (
                vec![
                    "Run cargo test".to_owned(),
                    "left: 400".into(),
                    "continued".into(),
                    "Error: Process completed with exit code 1.".into(),
                ],
                false
            )
        );
        // Without a step, up to the last error of all.
        assert_eq!(end(log, None).0.len(), 5);
    }

    #[test]
    fn the_last_two_hundred_lines_and_no_more_of_a_long_one() {
        let mut log = String::new();
        for n in 0..1000 {
            log.push_str(&format!("2026-12-02T18:43:59.0Z line {n}\n"));
        }
        let (lines, cut) = end(&log, None);
        assert_eq!((lines.len(), cut), (200, true));
        assert_eq!(
            (lines[0].as_str(), lines[199].as_str()),
            ("line 800", "line 999")
        );
        let long = format!("2026-12-02T18:43:59.0Z {}\nnext", "\u{e9}".repeat(500_000));
        let (lines, _) = end(&long, None);
        assert_eq!(lines[0].chars().count(), LINE_CHARS + 1);
        assert_eq!(lines[1], "next");
    }

    #[test]
    fn links_titles_and_control_characters_go() {
        assert_eq!(
            clean("a\u{1b}]8;;https://x\u{7}b\u{1b}]0;t\u{1b}\\c\u{8}\td"),
            "abc\td"
        );
        assert_eq!(clean("##[warning]careful"), "careful");
        assert_eq!(clean("##[not a mark"), "##[not a mark");
        assert_eq!(clean("\u{1b}[1;31"), "");
    }

    #[test]
    fn the_step_that_failed_is_found() {
        let job = serde_json::json!({ "steps": [
            { "name": "a", "conclusion": "success", "started_at": "1", "completed_at": "2" },
            { "name": "b", "conclusion": "failure", "started_at": "3", "completed_at": "4" },
        ]});
        assert_eq!(failed_step(&job).unwrap().name, "b");
        assert_eq!(failed_step(&Value::Null), None);
    }
}
