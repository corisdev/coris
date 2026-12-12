//! The branch picker's list, name checks and the parse of a refused switch.

use std::path::PathBuf;

use git2::BranchType;

use crate::status::git_error;
use crate::{BranchChoice, GitError};

pub(crate) fn choices(repo: &git2::Repository) -> Result<Vec<BranchChoice>, GitError> {
    let mut out = Vec::new();
    for item in repo.branches(None).map_err(git_error)? {
        let (branch, kind) = item.map_err(git_error)?;
        let Some(name) = branch.name().ok().flatten().map(str::to_owned) else {
            continue;
        };
        let remote = kind == BranchType::Remote;
        if remote && name.ends_with("/HEAD") {
            continue;
        }
        let time = branch
            .get()
            .target()
            .and_then(|oid| repo.find_commit(oid).ok())
            .map(|c| c.time().seconds());
        let upstream = if remote {
            None
        } else {
            branch
                .upstream()
                .ok()
                .and_then(|u| u.name().ok().flatten().map(str::to_owned))
        };
        out.push(BranchChoice {
            current: !remote && branch.is_head(),
            name,
            remote,
            upstream,
            time,
        });
    }
    out.sort_by(|a, b| {
        b.current
            .cmp(&a.current)
            .then(a.remote.cmp(&b.remote))
            .then(b.time.cmp(&a.time))
            .then(a.name.cmp(&b.name))
    });
    Ok(out)
}

/// Whether `name` can be a new branch, by libgit2's reference rules.
pub fn is_valid_branch_name(name: &str) -> Result<(), GitError> {
    if name.is_empty() {
        return Err(GitError::InvalidBranchName("Enter a branch name".into()));
    }
    let valid = !name.starts_with('-') && git2::Branch::name_is_valid(name).unwrap_or(false);
    if valid {
        Ok(())
    } else {
        Err(GitError::InvalidBranchName(format!(
            "\u{201c}{name}\u{201d} isn\u{2019}t a valid branch name"
        )))
    }
}

/// Checks a tag name as `git tag` would: not empty, not an option, and a
/// valid name under `refs/tags/`.
pub fn is_valid_tag_name(name: &str) -> Result<(), GitError> {
    if name.is_empty() {
        return Err(GitError::InvalidTagName("Enter a tag name".into()));
    }
    let valid =
        !name.starts_with('-') && git2::Reference::is_valid_name(&format!("refs/tags/{name}"));
    if valid {
        Ok(())
    } else {
        Err(GitError::InvalidTagName(format!(
            "\u{201c}{name}\u{201d} isn\u{2019}t a valid tag name"
        )))
    }
}

/// The files of git's "would be overwritten by checkout" refusal, for local
/// changes and for untracked files; `None` for any other output.
pub(crate) fn parse_would_overwrite(output: &str) -> Option<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut inside = false;
    let mut seen = false;
    for line in output.lines() {
        if line.contains("would be overwritten by checkout") {
            inside = true;
            seen = true;
        } else if inside && line.starts_with(['\t', ' ']) && !line.trim().is_empty() {
            files.push(PathBuf::from(line.trim()));
        } else {
            inside = false;
        }
    }
    seen.then_some(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_names_are_checked() {
        for good in ["v1.0.0", "release/2026-12"] {
            assert_eq!(is_valid_tag_name(good), Ok(()), "{good:?}");
        }
        assert_eq!(
            is_valid_tag_name(""),
            Err(GitError::InvalidTagName("Enter a tag name".into()))
        );
        for bad in ["-x", "a b", "a..b", "x.lock"] {
            assert!(
                matches!(is_valid_tag_name(bad), Err(GitError::InvalidTagName(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn names_are_checked() {
        assert!(is_valid_branch_name("fix/x").is_ok());
        for bad in ["", "bad..name", "a b", "-x"] {
            assert!(
                matches!(
                    is_valid_branch_name(bad),
                    Err(GitError::InvalidBranchName(_))
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_refused_switch_lists_its_files() {
        let local = "error: Your local changes to the following files would be overwritten by checkout:\n\ta.txt\n\tdir/b.txt\nPlease commit your changes or stash them before you switch branches.\nAborting";
        assert_eq!(
            parse_would_overwrite(local),
            Some(vec![PathBuf::from("a.txt"), PathBuf::from("dir/b.txt")])
        );
        let untracked = "error: The following untracked working tree files would be overwritten by checkout:\n\tnew.txt\nPlease move or remove them before you switch branches.\nAborting";
        assert_eq!(
            parse_would_overwrite(untracked),
            Some(vec![PathBuf::from("new.txt")])
        );
        assert_eq!(parse_would_overwrite("fatal: invalid reference: x"), None);
    }
}
