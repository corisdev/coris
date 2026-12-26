//! Where a finding points, and where its line is now (`087` R5, R6).

use std::path::{Path, PathBuf};

use super::{Anchor, Finding};

/// The fewest and the most lines kept on each side of a finding's line.
const AROUND: std::ops::RangeInclusive<usize> = 3..=20;

/// Where the line of a finding is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Same,
    /// 1-based.
    Moved {
        line: u32,
    },
    LineGone,
    /// The line is there, but not for certain the same one.
    Unclear,
    FileGone,
    /// The agent named the file only.
    NoLine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub place: Place,
    /// The file differs since the review.
    pub changed: bool,
}

/// Where `finding` is in the file's text of now; `None` when there is no
/// file.
pub fn place(finding: &Finding, now: Option<&str>) -> Now {
    // Without a file of the session's there is nothing to follow.
    if finding.path.is_none() {
        let place = finding.line.map_or(Place::NoLine, |_| Place::Same);
        return Now {
            place,
            changed: false,
        };
    }
    let Some(now) = now else {
        return Now {
            place: Place::FileGone,
            changed: true,
        };
    };
    let changed = finding.blob != Some(id(now));
    let place = match (finding.line, &finding.anchor) {
        (None, _) => Place::NoLine,
        (Some(_), _) if !changed => Place::Same,
        (Some(_), None) => Place::Unclear,
        (Some(line), Some(anchor)) => follow(line, anchor, now),
    };
    Now { place, changed }
}

fn follow(line: u32, anchor: &Anchor, now: &str) -> Place {
    let lines: Vec<&str> = now.lines().collect();
    let found = matches(&lines, anchor);
    let was = line as usize - 1;
    if found.contains(&was) {
        return Place::Same;
    }
    match found[..] {
        [at] => Place::Moved {
            line: at as u32 + 1,
        },
        [] if !lines.contains(&anchor.line.as_str()) => Place::LineGone,
        _ => Place::Unclear,
    }
}

/// The 0-based lines where the anchor's whole block stands.
fn matches(lines: &[&str], anchor: &Anchor) -> Vec<usize> {
    let block: Vec<&str> = anchor
        .before
        .iter()
        .chain([&anchor.line])
        .chain(&anchor.after)
        .map(String::as_str)
        .collect();
    lines
        .windows(block.len())
        .enumerate()
        .filter(|(_, window)| *window == block)
        .map(|(i, _)| i + anchor.before.len())
        .collect()
}

/// The text's id; line ends do not count, as an editor may change them.
fn id(text: &str) -> String {
    coris_git::blob_id(text.replace("\r\n", "\n").as_bytes())
}

/// Keeps what is needed to follow the finding in `text`, its file's text.
pub(crate) fn locate(finding: &mut Finding, text: &str) {
    finding.blob = Some(id(text));
    finding.anchor = finding.line.and_then(|line| anchor(text, line));
}

/// The line with as many around it as make it the only such place; `None`
/// when there is no such line or 20 on each side are not enough.
fn anchor(text: &str, line: u32) -> Option<Anchor> {
    let lines: Vec<&str> = text.lines().collect();
    let at = line as usize - 1;
    let the_line = lines.get(at)?.to_string();
    let own = |part: &[&str]| part.iter().map(|l| l.to_string()).collect();
    AROUND
        .map(|n| Anchor {
            before: own(&lines[at.saturating_sub(n)..at]),
            line: the_line.clone(),
            after: own(&lines[at + 1..(at + 1 + n).min(lines.len())]),
        })
        .find(|anchor| matches(&lines, anchor).len() == 1)
}

/// The file the agent means by `file`: in the working copy, else from the top
/// of its repository, and only when `contained` lets it.
pub(crate) fn resolve(
    file: &str,
    workdir: &Path,
    contained: impl Fn(&Path) -> Option<PathBuf>,
) -> Option<PathBuf> {
    let inside = |base: &Path| contained(&base.join(file)).filter(|p| p.is_file());
    inside(workdir).or_else(|| {
        let repo = coris_git::GitRepository::open(workdir).ok()?;
        inside(repo.root())
    })
}
