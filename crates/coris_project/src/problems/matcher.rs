//! Problem matchers in the form of `tasks.json` (`076` FR-001, US4): reading
//! one, refusing what cannot be used, and matching lines with it.

use std::path::{Path, PathBuf};

use regex::{Captures, Regex, RegexBuilder};
use serde_json::{Map, Value};

use super::{Severity, builtin};

/// The most memory a pattern may take once built.
const PATTERN_SIZE: usize = 2 * 1024 * 1024;

/// Where the paths a tool prints start.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Base {
    /// The task's directory or one above it: Cargo prints paths from the
    /// root of its workspace.
    Near,
    /// Only full paths count.
    Absolute,
    Folder(PathBuf),
}

#[derive(Debug, Clone)]
struct Pattern {
    regex: Regex,
    /// The groups that hold each part.
    file: Option<usize>,
    location: Option<usize>,
    line: Option<usize>,
    column: Option<usize>,
    end_line: Option<usize>,
    end_column: Option<usize>,
    severity: Option<usize>,
    code: Option<usize>,
    message: Option<usize>,
    /// The problem is about the file, not a place in it.
    whole_file: bool,
    repeats: bool,
}

/// One matcher, ready to read lines.
#[derive(Debug, Clone)]
pub struct Matcher {
    patterns: Vec<Pattern>,
    severity: Severity,
    pub(super) base: Base,
    begins: Option<Regex>,
    ends: Option<Regex>,
}

/// What the lines of one problem said so far.
#[derive(Debug, Clone, Default)]
pub(super) struct Parts {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub end: Option<(u32, u32)>,
    pub severity: Option<Severity>,
    pub code: Option<String>,
    pub message: Option<String>,
}

/// Where a matcher is in its patterns.
#[derive(Debug, Clone, Default)]
pub(super) struct Progress {
    next: usize,
    parts: Parts,
}

impl Matcher {
    /// The matchers of a task that names none.
    pub fn unnamed() -> Vec<Self> {
        let value = serde_json::from_str(builtin::UNNAMED).expect("the built-in matchers");
        let here = Path::new("");
        read(&value, here, here, Base::Near).expect("the built-in matchers")
    }

    /// The matchers a `problemMatcher` stands for; none for an empty list.
    /// `folder` and `dir` fill `${workspaceFolder}` and `${cwd}`. The error
    /// says why they cannot be used.
    pub fn read(value: &Value, folder: &Path, dir: &Path) -> Result<Vec<Self>, String> {
        read(value, folder, dir, Base::Folder(folder.to_path_buf()))
    }

    /// Knows when a round begins and ends.
    pub fn has_rounds(&self) -> bool {
        self.ends.is_some()
    }

    pub(super) fn begins(&self, line: &str) -> bool {
        self.begins.as_ref().is_some_and(|r| r.is_match(line))
    }

    pub(super) fn ends(&self, line: &str) -> bool {
        self.ends.as_ref().is_some_and(|r| r.is_match(line))
    }

    /// Reads one line; the parts of a problem once its last line came.
    pub(super) fn line(&self, progress: &mut Progress, line: &str) -> Option<Parts> {
        if progress.next > 0 {
            if let Some(parts) = self.step(progress, line) {
                return parts;
            }
            *progress = Progress::default();
        }
        self.step(progress, line).flatten()
    }

    /// `None` when the line is not what the matcher waits for.
    fn step(&self, progress: &mut Progress, line: &str) -> Option<Option<Parts>> {
        let last = self.patterns.len() - 1;
        let at = progress.next.min(last);
        let pattern = &self.patterns[at];
        let found = pattern.regex.captures(line)?;
        let mut parts = progress.parts.clone();
        pattern.take(&found, &mut parts);
        if at < last {
            *progress = Progress {
                next: at + 1,
                parts,
            };
            return Some(None);
        }
        if pattern.repeats && last > 0 {
            // The lines before it stand for each repetition.
            progress.next = last + 1;
        } else {
            *progress = Progress::default();
        }
        parts.severity = parts.severity.or(Some(self.severity));
        if pattern.whole_file {
            parts.line = parts.line.or(Some(1));
        }
        Some(Some(parts))
    }
}

impl Pattern {
    fn take(&self, found: &Captures<'_>, parts: &mut Parts) {
        let text = |group: Option<usize>| {
            let text = found.get(group?)?.as_str().trim();
            (!text.is_empty()).then(|| text.to_owned())
        };
        let number = |group| text(group)?.parse::<u32>().ok();
        parts.file = text(self.file).or(parts.file.take());
        parts.code = text(self.code).or(parts.code.take());
        parts.message = text(self.message).or(parts.message.take());
        parts.severity = (text(self.severity))
            .and_then(|s| Severity::of(&s))
            .or(parts.severity);
        parts.line = number(self.line).or(parts.line);
        parts.column = number(self.column).or(parts.column);
        if let Some(line) = number(self.end_line).or(parts.line) {
            parts.end = number(self.end_column).map(|c| (line, c)).or(parts.end);
        }
        if let Some(place) = text(self.location) {
            // "line", "line,column" or "line,column,endLine,endColumn".
            let numbers: Vec<u32> = place.split(',').flat_map(|n| n.trim().parse()).collect();
            match numbers[..] {
                [line] => parts.line = Some(line),
                [line, column] => (parts.line, parts.column) = (Some(line), Some(column)),
                [line, column, end, end_column] => {
                    (parts.line, parts.column) = (Some(line), Some(column));
                    parts.end = Some((end, end_column));
                }
                _ => {}
            }
        }
    }
}

fn named(name: &str) -> Option<Value> {
    let all: Value = serde_json::from_str(builtin::NAMED).expect("the built-in matchers");
    all.get(name).cloned()
}

fn read(value: &Value, folder: &Path, dir: &Path, base: Base) -> Result<Vec<Matcher>, String> {
    match value {
        Value::Array(list) => {
            let mut all = Vec::new();
            for one in list {
                all.extend(read(one, folder, dir, base.clone())?);
            }
            Ok(all)
        }
        Value::String(name) => match named(name) {
            Some(value) => read(&value, folder, dir, Base::Near),
            None => Err(format!(
                "Coris does not have the matcher \u{201c}{name}\u{201d}"
            )),
        },
        Value::Object(own) => match own.get("base").and_then(Value::as_str) {
            None => Ok(vec![matcher(own, folder, dir, base)?]),
            // What the file says goes over what it builds on.
            Some(name) => {
                let under = named(name).ok_or_else(|| {
                    format!("Coris does not have the matcher \u{201c}{name}\u{201d}")
                })?;
                let over = |under: &Value| {
                    let mut all = under.as_object().cloned().unwrap_or_default();
                    all.extend(own.clone());
                    match under.get("base") {
                        Some(base) => all.insert("base".into(), base.clone()),
                        None => all.remove("base"),
                    };
                    Value::Object(all)
                };
                let joined = match &under {
                    Value::Array(list) => Value::Array(list.iter().map(over).collect()),
                    one => over(one),
                };
                read(&joined, folder, dir, Base::Near)
            }
        },
        _ => Err("problemMatcher is not a name, a matcher or a list".into()),
    }
}

fn matcher(
    own: &Map<String, Value>,
    folder: &Path,
    dir: &Path,
    base: Base,
) -> Result<Matcher, String> {
    let severity = match own.get("severity").and_then(Value::as_str) {
        Some(text) => Severity::of(text).unwrap_or(Severity::Error),
        None => Severity::Error,
    };
    let patterns = match own.get("pattern").or(own.get("patterns")) {
        Some(value) => patterns(value)?,
        None => return Err("a matcher has no pattern".into()),
    };
    // `watching` is the older name.
    let background = own.get("background").or(own.get("watching"));
    let edge = |key: &str| {
        let value = background.and_then(|b| b.get(key));
        let text = value.and_then(|v| v.as_str().or_else(|| v.get("regexp")?.as_str()));
        text.map(regex).transpose()
    };
    Ok(Matcher {
        patterns,
        severity,
        base: match own.get("fileLocation") {
            Some(value) => file_location(value, folder, dir)?,
            None => base,
        },
        begins: edge("beginsPattern")?,
        ends: edge("endsPattern")?,
    })
}

fn file_location(value: &Value, folder: &Path, dir: &Path) -> Result<Base, String> {
    let list = value.as_array();
    let kind = match list {
        Some(list) => list.first().and_then(Value::as_str),
        None => value.as_str(),
    };
    let from = list.and_then(|l| l.get(1)).and_then(Value::as_str);
    match kind {
        Some("absolute") => Ok(Base::Absolute),
        // A full path is one for both: joining it to a folder gives it back.
        Some("relative" | "autoDetect" | "autodetect") => {
            let from = from
                .unwrap_or("${workspaceFolder}")
                .replace("${workspaceFolder}", &folder.to_string_lossy())
                .replace("${workspaceRoot}", &folder.to_string_lossy())
                .replace("${cwd}", &dir.to_string_lossy());
            if from.contains("${") {
                return Err(format!("the fileLocation {from} cannot be filled in"));
            }
            Ok(Base::Folder(folder.join(from)))
        }
        Some(kind) => Err(format!(
            "the fileLocation \u{201c}{kind}\u{201d} is not supported"
        )),
        None => Err("fileLocation is not a name or a list".into()),
    }
}

fn patterns(value: &Value) -> Result<Vec<Pattern>, String> {
    let patterns = match value {
        Value::String(name) => {
            let matcher = named(name).map(|m| m.get(0).cloned().unwrap_or(m));
            let pattern = matcher.and_then(|m| m.get("pattern").cloned());
            return match pattern {
                Some(value) => patterns(&value),
                None => Err(format!(
                    "Coris does not have the pattern \u{201c}{name}\u{201d}"
                )),
            };
        }
        Value::Array(list) => list
            .iter()
            .map(|one| pattern(one, false))
            .collect::<Result<Vec<_>, _>>()?,
        one => vec![pattern(one, true)?],
    };
    let any = |has: fn(&Pattern) -> bool| patterns.iter().any(has);
    if patterns.is_empty() {
        return Err("a matcher has no pattern".into());
    }
    if !any(|p| p.file.is_some()) || !any(|p| p.message.is_some()) {
        return Err("a matcher needs a file and a message".into());
    }
    if !any(|p| p.whole_file || p.line.is_some() || p.location.is_some()) {
        return Err("a matcher needs a line".into());
    }
    Ok(patterns)
}

fn pattern(value: &Value, only: bool) -> Result<Pattern, String> {
    let text = value.get("regexp").and_then(Value::as_str);
    let regex = regex(text.ok_or("a pattern has no regexp")?)?;
    let group = |key: &str| -> Result<Option<usize>, String> {
        let Some(at) = value.get(key).and_then(Value::as_u64) else {
            return Ok(None);
        };
        let at = at as usize;
        if at >= regex.captures_len() {
            return Err(format!(
                "the pattern has no group {at} for \u{201c}{key}\u{201d}"
            ));
        }
        Ok(Some(at))
    };
    let mut pattern = Pattern {
        file: group("file")?,
        location: group("location")?,
        line: group("line")?,
        column: group("column")?.or(group("character")?),
        end_line: group("endLine")?,
        end_column: group("endColumn")?,
        severity: group("severity")?,
        code: group("code")?,
        message: group("message")?,
        whole_file: value.get("kind").and_then(Value::as_str) == Some("file"),
        repeats: value.get("loop").and_then(Value::as_bool) == Some(true),
        regex,
    };
    if only {
        // What VS Code takes for a single pattern that leaves parts out.
        let groups = pattern.regex.captures_len();
        let or = |group: Option<usize>, at: usize| group.or((at < groups).then_some(at));
        pattern.file = or(pattern.file, 1);
        pattern.message = pattern.message.or(Some(0));
        if pattern.location.is_none() && !pattern.whole_file && pattern.line.is_none() {
            pattern.line = or(None, 2);
            pattern.column = or(pattern.column, 3);
        }
    }
    Ok(pattern)
}

fn regex(text: &str) -> Result<Regex, String> {
    RegexBuilder::new(&from_javascript(text))
        .size_limit(PATTERN_SIZE)
        .build()
        .map_err(|error| {
            let why = match error {
                regex::Error::CompiledTooBig(_) => "it is too big".to_owned(),
                error => {
                    let text = error.to_string();
                    let last = text.lines().last().unwrap_or_default();
                    last.trim_start_matches("error: ").to_owned()
                }
            };
            format!("a pattern cannot be used: {why}")
        })
}

/// In a class, `[`, `&` and `~` are plain characters in JavaScript and may
/// be operators here; so is a `-` after `\w` and the like.
fn from_javascript(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut class, mut escaped, mut after_set) = (false, false, false);
    for c in text.chars() {
        let set = std::mem::take(&mut after_set);
        if escaped {
            escaped = false;
            after_set = "dDsSwW".contains(c);
        } else {
            match c {
                '\\' => escaped = true,
                '[' if !class => class = true,
                ']' if class => class = false,
                '[' | '&' | '~' if class => out.push('\\'),
                '-' if class && set => out.push('\\'),
                _ => {}
            }
        }
        out.push(c);
    }
    out
}
