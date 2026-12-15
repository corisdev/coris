//! Line blame of one file (`018` User Story 8): which commit last changed
//! each line, read through `git2`, with the unsaved buffer taken into account
//! so edited lines read "Not committed yet" without shifting the others.

use std::path::Path;

use crate::status::git_error;
use crate::{CommitId, GitError};

/// A commit that last changed some lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameCommit {
    pub id: CommitId,
    /// The first 7 characters of the id.
    pub short_id: String,
    pub author: String,
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    /// First line of the message.
    pub summary: String,
}

/// The blame of a file: a commit for each line, `None` for a line not
/// committed yet.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Blame {
    commits: Vec<BlameCommit>,
    lines: Vec<Option<usize>>,
    /// The strength of each commit's age bar, by index into `commits`.
    strength: Vec<f32>,
}

impl Blame {
    /// From the commit of each line; `commits` in any order. Mostly for tests
    /// and doubles; [`read`] builds it from a repository.
    pub fn new(commits: Vec<BlameCommit>, lines: Vec<Option<usize>>) -> Self {
        // Newest strongest: rank the distinct times, newest 1.0, oldest 0.25.
        let mut times: Vec<i64> = commits.iter().map(|c| c.time).collect();
        times.sort_unstable();
        times.dedup();
        let strength = commits
            .iter()
            .map(|c| {
                let rank = times.binary_search(&c.time).unwrap_or(0);
                if times.len() <= 1 {
                    1.
                } else {
                    0.25 + 0.75 * rank as f32 / (times.len() - 1) as f32
                }
            })
            .collect();
        Self {
            commits,
            lines,
            strength,
        }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The commit of a zero-based line; `None` when it is not committed yet
    /// or past the end.
    pub fn commit(&self, line: usize) -> Option<&BlameCommit> {
        self.lines
            .get(line)
            .copied()
            .flatten()
            .map(|ix| &self.commits[ix])
    }

    /// Whether the line is in range and not committed yet.
    pub fn is_uncommitted(&self, line: usize) -> bool {
        matches!(self.lines.get(line), Some(None))
    }

    /// Whether the line starts a run of lines from one commit (or of lines
    /// not committed yet): the gutter labels only these.
    pub fn starts_run(&self, line: usize) -> bool {
        line < self.lines.len() && (line == 0 || self.lines[line] != self.lines[line - 1])
    }

    /// How strong the line's age bar is, 0 to 1: the newest commit of the
    /// file 1, the oldest 0.25, a line not committed yet 0.
    pub fn strength(&self, line: usize) -> f32 {
        self.lines
            .get(line)
            .copied()
            .flatten()
            .map_or(0., |ix| self.strength[ix])
    }
}

/// The blame of `path` (relative to the working tree) at HEAD, moved onto
/// `buffer` when given, so its unsaved lines read as not committed.
pub(crate) fn read(
    repo: &git2::Repository,
    path: &Path,
    buffer: Option<&str>,
) -> Result<Blame, GitError> {
    let head = repo
        .head()
        .and_then(|h| h.peel_to_tree())
        .map_err(git_error)?;
    if head.get_path(path).is_err() {
        return Err(GitError::NotCommitted(path.to_path_buf()));
    }
    let at_head = repo.blame_file(path, None).map_err(git_error)?;
    let blame = match buffer {
        Some(text) => at_head.blame_buffer(text.as_bytes()).map_err(git_error)?,
        None => at_head,
    };
    let line_count = match buffer {
        Some(text) => text.lines().count(),
        None => blame.iter().map(|h| h.lines_in_hunk()).sum(),
    };
    collect(repo, &blame, line_count)
}

/// The blame of `path` as it is in commit `at` (`032` US6.6: the merge
/// editor's Incoming and Current panes).
pub(crate) fn read_at(
    repo: &git2::Repository,
    path: &Path,
    at: &CommitId,
) -> Result<Blame, GitError> {
    let oid = git2::Oid::from_str(&at.0).map_err(git_error)?;
    let mut options = git2::BlameOptions::new();
    options.newest_commit(oid);
    let blame = repo
        .blame_file(path, Some(&mut options))
        .map_err(git_error)?;
    let line_count = blame.iter().map(|h| h.lines_in_hunk()).sum();
    collect(repo, &blame, line_count)
}

fn collect(
    repo: &git2::Repository,
    blame: &git2::Blame,
    line_count: usize,
) -> Result<Blame, GitError> {
    let mut commits: Vec<BlameCommit> = Vec::new();
    let mut lines = vec![None; line_count];
    for hunk in blame.iter() {
        let oid = hunk.final_commit_id();
        let ix = if oid.is_zero() {
            None
        } else {
            let id = oid.to_string();
            match commits.iter().position(|c| c.id.0 == id) {
                Some(ix) => Some(ix),
                None => {
                    let commit = repo.find_commit(oid).map_err(git_error)?;
                    let author = commit.author();
                    commits.push(BlameCommit {
                        short_id: id[..7.min(id.len())].to_owned(),
                        id: CommitId(id),
                        author: author.name().unwrap_or("").to_owned(),
                        time: author.when().seconds(),
                        summary: commit.summary().ok().flatten().unwrap_or("").to_owned(),
                    });
                    Some(commits.len() - 1)
                }
            }
        };
        // `final_start_line` is one-based.
        let start = hunk.final_start_line().saturating_sub(1);
        for line in lines.iter_mut().skip(start).take(hunk.lines_in_hunk()) {
            *line = ix;
        }
    }
    Ok(Blame::new(commits, lines))
}

/// The commit that last changed `line` (zero-based) of `path` as it is in
/// commit `at` (`032` US6.5).
pub(crate) fn line_commit(
    repo: &git2::Repository,
    path: &Path,
    at: &CommitId,
    line: usize,
) -> Result<Option<CommitId>, GitError> {
    let oid = git2::Oid::from_str(&at.0).map_err(git_error)?;
    let mut options = git2::BlameOptions::new();
    options
        .newest_commit(oid)
        .min_line(line + 1)
        .max_line(line + 1);
    let blame = repo
        .blame_file(path, Some(&mut options))
        .map_err(git_error)?;
    Ok(blame
        .get_line(line + 1)
        .map(|h| h.final_commit_id())
        .filter(|id| !id.is_zero())
        .map(|id| CommitId(id.to_string())))
}

/// The newest commit at or before `from`, on its first-parent line, that
/// changed `path` (`032` US6.5: the side's previous revision).
pub(crate) fn last_change(
    repo: &git2::Repository,
    path: &Path,
    from: &CommitId,
) -> Result<Option<CommitId>, GitError> {
    let mut at = Some(
        repo.find_commit(git2::Oid::from_str(&from.0).map_err(git_error)?)
            .map_err(git_error)?,
    );
    let entry = |commit: &git2::Commit| -> Option<git2::Oid> {
        commit.tree().ok()?.get_path(path).ok().map(|e| e.id())
    };
    while let Some(commit) = at {
        let parent = commit.parent(0).ok();
        if parent.as_ref().and_then(entry) != entry(&commit) {
            return Ok(Some(CommitId(commit.id().to_string())));
        }
        at = parent;
    }
    Ok(None)
}

/// The commit HEAD points at; `None` on an unborn branch.
pub(crate) fn head_commit(repo: &git2::Repository) -> Result<Option<CommitId>, GitError> {
    match repo.head() {
        Ok(head) => {
            let commit = head.peel_to_commit().map_err(git_error)?;
            Ok(Some(CommitId(commit.id().to_string())))
        }
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => Ok(None),
        Err(e) => Err(git_error(e)),
    }
}

/// The first parent of `id`; `None` for a root commit.
pub(crate) fn first_parent(
    repo: &git2::Repository,
    id: &CommitId,
) -> Result<Option<CommitId>, GitError> {
    let oid = git2::Oid::from_str(&id.0).map_err(git_error)?;
    let commit = repo.find_commit(oid).map_err(git_error)?;
    Ok(commit.parent_id(0).ok().map(|p| CommitId(p.to_string())))
}

/// The oldest commit after `after`, on HEAD's first-parent line, that
/// changed `path` (`041`: the file's next revision).
pub(crate) fn next_change(
    repo: &git2::Repository,
    path: &Path,
    after: &CommitId,
) -> Result<Option<CommitId>, GitError> {
    let after = git2::Oid::from_str(&after.0).map_err(git_error)?;
    let Some(head) = head_commit(repo)? else {
        return Ok(None);
    };
    let entry = |commit: &git2::Commit| -> Option<git2::Oid> {
        commit.tree().ok()?.get_path(path).ok().map(|e| e.id())
    };
    let mut at = Some(
        repo.find_commit(git2::Oid::from_str(&head.0).map_err(git_error)?)
            .map_err(git_error)?,
    );
    // Walking back from HEAD, the last change seen before reaching `after`.
    let mut newer = None;
    while let Some(commit) = at {
        if commit.id() == after {
            return Ok(newer);
        }
        let parent = commit.parent(0).ok();
        if parent.as_ref().and_then(entry) != entry(&commit) {
            newer = Some(CommitId(commit.id().to_string()));
        }
        at = parent;
    }
    Ok(None)
}

/// A blame age in the gutter's few characters: "now", "9 min", "3 h",
/// "2 d", "4 mo", "1 y".
pub fn compact_age(time: i64, now: i64) -> String {
    let s = (now - time).max(0);
    match s {
        0..60 => "now".into(),
        60..3_600 => format!("{} min", s / 60),
        3_600..86_400 => format!("{} h", s / 3_600),
        86_400..2_592_000 => format!("{} d", s / 86_400),
        2_592_000..31_536_000 => format!("{} mo", s / 2_592_000),
        _ => format!("{} y", s / 31_536_000),
    }
}

/// A blame age in a sentence: "just now", "9 min ago", "yesterday",
/// "3 days ago", "4 months ago", "2 years ago".
pub fn age_ago(time: i64, now: i64) -> String {
    let s = (now - time).max(0);
    let ago = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match s {
        0..60 => "just now".into(),
        60..3_600 => format!("{} min ago", s / 60),
        3_600..86_400 => ago(s / 3_600, "hour"),
        86_400..172_800 => "yesterday".into(),
        172_800..2_592_000 => ago(s / 86_400, "day"),
        2_592_000..31_536_000 => ago(s / 2_592_000, "month"),
        _ => ago(s / 31_536_000, "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=Ann",
                "-c",
                "user.email=ann@example.com",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn commit(dir: &Path, text: &str, message: &str) {
        std::fs::write(dir.join("a.txt"), text).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-q", "-m", message]);
    }

    #[test]
    fn each_line_names_the_commit_that_last_changed_it() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        commit(dir.path(), "one\ntwo\nthree\n", "first");
        commit(dir.path(), "one\nTWO\nthree\n", "second\n\nbody");
        let repo = git2::Repository::open(dir.path()).unwrap();
        let blame = read(&repo, Path::new("a.txt"), None).unwrap();
        assert_eq!(blame.len(), 3);
        let summaries: Vec<&str> = (0..3)
            .map(|l| blame.commit(l).unwrap().summary.as_str())
            .collect();
        assert_eq!(summaries, ["first", "second", "first"]);
        assert_eq!(blame.commit(0).unwrap().author, "Ann");
        assert_eq!(blame.commit(0).unwrap().short_id.len(), 7);
        assert!(blame.starts_run(0) && blame.starts_run(1) && blame.starts_run(2));

        // An unsaved line is not committed and the others keep their commit.
        let blame = read(&repo, Path::new("a.txt"), Some("new\none\nTWO\nthree\n")).unwrap();
        assert_eq!(blame.len(), 4);
        assert!(blame.is_uncommitted(0) && blame.commit(0).is_none());
        assert_eq!(blame.commit(1).unwrap().summary, "first");
        assert_eq!(blame.commit(2).unwrap().summary, "second");
        assert_eq!(blame.strength(0), 0.);
    }

    #[test]
    fn a_file_not_in_head_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        commit(dir.path(), "a\n", "first");
        std::fs::write(dir.path().join("new.txt"), "x\n").unwrap();
        let repo = git2::Repository::open(dir.path()).unwrap();
        assert_eq!(
            read(&repo, Path::new("new.txt"), None),
            Err(GitError::NotCommitted("new.txt".into()))
        );
    }

    #[test]
    fn runs_and_age_bars() {
        let c = |n: i64| BlameCommit {
            id: CommitId(format!("{n:040}")),
            short_id: format!("{n:07}"),
            author: "A".into(),
            time: n,
            summary: String::new(),
        };
        let blame = Blame::new(
            vec![c(100), c(300), c(200)],
            vec![Some(0), Some(0), Some(1), None, None, Some(2)],
        );
        let starts: Vec<bool> = (0..6).map(|l| blame.starts_run(l)).collect();
        assert_eq!(starts, [true, false, true, true, false, true]);
        assert_eq!(blame.strength(2), 1., "newest");
        assert_eq!(blame.strength(0), 0.25, "oldest");
        assert_eq!(blame.strength(5), 0.625);
        assert!(!blame.starts_run(6));
    }

    #[test]
    fn ages_read_short_and_in_a_sentence() {
        let now = 100_000_000;
        assert_eq!(compact_age(now - 30, now), "now");
        assert_eq!(compact_age(now - 540, now), "9 min");
        assert_eq!(compact_age(now - 3 * 3_600, now), "3 h");
        assert_eq!(compact_age(now - 2 * 86_400, now), "2 d");
        assert_eq!(compact_age(now - 4 * 2_592_000, now), "4 mo");
        assert_eq!(compact_age(now - 31_536_000, now), "1 y");
        assert_eq!(age_ago(now - 30, now), "just now");
        assert_eq!(age_ago(now - 540, now), "9 min ago");
        assert_eq!(age_ago(now - 3_600, now), "1 hour ago");
        assert_eq!(age_ago(now - 100_000, now), "yesterday");
        assert_eq!(age_ago(now - 3 * 86_400, now), "3 days ago");
    }
}
