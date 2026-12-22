//! What an agent reads to draft a commit message or a pull request (`031`
//! R5, R6): read with `git2`, so nothing runs.

use std::path::{Path, PathBuf};

use git2::DiffOptions;

use crate::status::git_error;
use crate::{DiffSide, FileDiff, GitError, patch_text};

/// The line [`patch_text`] ends a cut patch with.
const CUT: &str = "[diff cut here]\n";
/// Commits of a pull request sent to the agent; more are counted.
const MAX_COMMITS: usize = 100;
/// The pull request template, at most.
const MAX_TEMPLATE: usize = 4_000;

/// The commit box's draft source (data-model.md `CommitDraftSource`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDraftSource {
    pub patch: String,
    pub cut: bool,
    /// Every changed path, past the cut too.
    pub paths: Vec<String>,
    /// From the staged changes only; else every change.
    pub staged: bool,
    /// The current branch's latest subjects, newest first.
    pub subjects: Vec<String>,
}

/// A pull request's draft source (data-model.md `PullRequestSource`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestSource {
    pub head: String,
    pub base: String,
    /// Summary and body of each of the head's commits, oldest first.
    pub commits: Vec<(String, String)>,
    /// Commits past [`MAX_COMMITS`].
    pub more: usize,
    pub patch: String,
    pub cut: bool,
    pub paths: Vec<String>,
    pub template: Option<String>,
}

impl PullRequestSource {
    /// Whether the head has commits the base lacks.
    pub fn ahead(&self) -> bool {
        !self.commits.is_empty()
    }
}

pub(crate) fn recent_subjects(repo: &git2::Repository, n: usize) -> Result<Vec<String>, GitError> {
    let mut walk = repo.revwalk().map_err(git_error)?;
    if walk.push_head().is_err() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for oid in walk.take(n) {
        let commit = repo
            .find_commit(oid.map_err(git_error)?)
            .map_err(git_error)?;
        out.push(
            commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or_default()
                .to_owned(),
        );
    }
    Ok(out)
}

pub(crate) fn commit_source(
    repo: &git2::Repository,
    root: &Path,
    limit: usize,
) -> Result<CommitDraftSource, GitError> {
    let head = match repo.head() {
        Ok(head) => Some(head.peel_to_tree().map_err(git_error)?),
        Err(_) => None,
    };
    let index = repo.index().map_err(git_error)?;
    let mut options = DiffOptions::new();
    options.context_lines(3);
    let mut staged = repo
        .diff_tree_to_index(head.as_ref(), Some(&index), Some(&mut options))
        .map_err(git_error)?;
    staged.find_similar(None).map_err(git_error)?;
    let (diff, side, is_staged) = if staged.deltas().len() > 0 {
        (staged, DiffSide::Staged, true)
    } else {
        let mut options = DiffOptions::new();
        options
            .context_lines(3)
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .show_untracked_content(true);
        let mut all = repo
            .diff_tree_to_workdir_with_index(head.as_ref(), Some(&mut options))
            .map_err(git_error)?;
        all.find_similar(None).map_err(git_error)?;
        (all, DiffSide::Proposed, false)
    };
    let files = files(repo, root, &diff, side, None)?;
    let (patch, cut, paths) = patch_of(&files, limit);
    Ok(CommitDraftSource {
        patch,
        cut,
        paths,
        staged: is_staged,
        subjects: recent_subjects(repo, 20)?,
    })
}

pub(crate) fn pull_request_source(
    repo: &git2::Repository,
    root: &Path,
    head: &str,
    base: &str,
    limit: usize,
) -> Result<PullRequestSource, GitError> {
    let commit = |name: &str| {
        repo.revparse_single(name)
            .and_then(|o| o.peel_to_commit())
            .map_err(git_error)
    };
    let tip = commit(&format!("refs/heads/{head}"))?;
    let base_tip = commit(base)?;
    let merge_base = repo
        .merge_base(tip.id(), base_tip.id())
        .map_err(git_error)?;

    let mut walk = repo.revwalk().map_err(git_error)?;
    walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::REVERSE)
        .map_err(git_error)?;
    walk.push(tip.id()).map_err(git_error)?;
    walk.hide(merge_base).map_err(git_error)?;
    let mut commits = Vec::new();
    let mut more = 0;
    for oid in walk {
        let oid = oid.map_err(git_error)?;
        if commits.len() == MAX_COMMITS {
            more += 1;
            continue;
        }
        let c = repo.find_commit(oid).map_err(git_error)?;
        let body = c
            .body()
            .ok()
            .flatten()
            .unwrap_or_default()
            .trim()
            .to_owned();
        let summary = c.summary().ok().flatten().unwrap_or_default().to_owned();
        commits.push((summary, body));
    }

    let old = repo
        .find_commit(merge_base)
        .and_then(|c| c.tree())
        .map_err(git_error)?;
    let new = tip.tree().map_err(git_error)?;
    let mut options = DiffOptions::new();
    options.context_lines(3);
    let mut diff = repo
        .diff_tree_to_tree(Some(&old), Some(&new), Some(&mut options))
        .map_err(git_error)?;
    diff.find_similar(None).map_err(git_error)?;
    let files = files(
        repo,
        root,
        &diff,
        DiffSide::Commit,
        Some((Some(&old), &new)),
    )?;
    let (patch, cut, paths) = patch_of(&files, limit);
    Ok(PullRequestSource {
        head: head.to_owned(),
        base: base.to_owned(),
        commits,
        more,
        patch,
        cut,
        paths,
        template: template(repo, &new),
    })
}

fn files(
    repo: &git2::Repository,
    root: &Path,
    diff: &git2::Diff,
    side: DiffSide,
    trees: Option<crate::diff::Trees>,
) -> Result<Vec<FileDiff>, GitError> {
    (0..diff.deltas().len())
        .map(|i| {
            let delta = diff.get_delta(i).expect("index from the same diff");
            let path = delta
                .new_file()
                .path()
                .or_else(|| delta.old_file().path())
                .map(Path::to_path_buf)
                .unwrap_or_default();
            crate::diff::convert(repo, root, diff, i, &path, side, trees)
        })
        .collect()
}

fn patch_of(files: &[FileDiff], limit: usize) -> (String, bool, Vec<String>) {
    let patch = patch_text(files, limit);
    let cut = patch.ends_with(CUT);
    let paths = files
        .iter()
        .map(|f| f.path.to_string_lossy().into_owned())
        .collect();
    (patch, cut, paths)
}

/// The pull request template in `tree` (spec Assumptions): the first of
/// these places, in any letter case; none when a template folder holds
/// several.
fn template(repo: &git2::Repository, tree: &git2::Tree) -> Option<String> {
    const PLACES: [&str; 4] = [
        ".github/pull_request_template.md",
        "pull_request_template.md",
        "docs/pull_request_template.md",
        ".gitlab/merge_request_templates/default.md",
    ];
    let several = [".github", "", "docs"].iter().any(|dir| {
        let folder = PathBuf::from(dir).join("pull_request_template");
        find(repo, tree, &folder)
            .and_then(|o| o.into_tree().ok())
            .is_some_and(|t| t.len() > 1)
    });
    if several {
        return None;
    }
    let blob = PLACES
        .iter()
        .find_map(|p| find(repo, tree, Path::new(p)).and_then(|o| o.into_blob().ok()))?;
    let text = String::from_utf8_lossy(blob.content());
    let mut cut = text.len().min(MAX_TEMPLATE);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    Some(text[..cut].to_owned())
}

/// The object at `path` in `tree`, matching each name in any letter case.
fn find<'r>(
    repo: &'r git2::Repository,
    tree: &git2::Tree,
    path: &Path,
) -> Option<git2::Object<'r>> {
    let mut object = repo.find_object(tree.id(), None).ok()?;
    for part in path.components() {
        let name = part.as_os_str().to_str()?;
        let dir = object.into_tree().ok()?;
        let entry = dir
            .iter()
            .find(|e| e.name().is_ok_and(|n| n.eq_ignore_ascii_case(name)))?;
        object = entry.to_object(repo).ok()?;
    }
    Some(object)
}
