//! Branches, remotes, stashes and tags, read with `git2`.

use git2::{BranchType, Oid};

use crate::status::git_error;
use crate::{CommitId, GitError, RefDetail, RefEntry, RefKind};

pub(crate) fn read(repo: &mut git2::Repository, kind: RefKind) -> Result<Vec<RefEntry>, GitError> {
    match kind {
        RefKind::Branch => branches(repo),
        RefKind::Remote => remotes(repo),
        RefKind::Stash => stashes(repo),
        RefKind::Tag => tags(repo),
    }
}

fn commit_time(repo: &git2::Repository, oid: Oid) -> Option<i64> {
    repo.find_commit(oid).ok().map(|c| c.time().seconds())
}

/// The default branch for `remote`: what `refs/remotes/<remote>/HEAD`
/// points to, else local `main`, else `master`. Its local name and tip.
pub(crate) fn default_branch(repo: &git2::Repository, remote: &str) -> Option<(String, Oid)> {
    let remote_head = format!("refs/remotes/{remote}/HEAD");
    if let Ok(reference) = repo.find_reference(&remote_head)
        && let Ok(Some(target)) = reference.symbolic_target()
    {
        let prefix = format!("refs/remotes/{remote}/");
        let name = target.strip_prefix(&prefix).unwrap_or(target).to_owned();
        if let Ok(oid) = repo.refname_to_id(target) {
            return Some((name, oid));
        }
    }
    ["main", "master"].into_iter().find_map(|name| {
        let branch = repo.find_branch(name, BranchType::Local).ok()?;
        Some((name.to_owned(), branch.get().target()?))
    })
}

fn branches(repo: &git2::Repository) -> Result<Vec<RefEntry>, GitError> {
    let mut out = Vec::new();
    for item in repo.branches(Some(BranchType::Local)).map_err(git_error)? {
        let (branch, _) = item.map_err(git_error)?;
        let Some(name) = branch.name().ok().flatten().map(str::to_owned) else {
            continue;
        };
        let Some(tip) = branch.get().target() else {
            continue;
        };
        let mut detail = RefDetail {
            time: commit_time(repo, tip),
            ..RefDetail::default()
        };
        if let Ok(upstream) = branch.upstream() {
            detail.upstream = upstream.name().ok().flatten().map(str::to_owned);
            if let Some(theirs) = upstream.get().target()
                && let Ok((ahead, behind)) = repo.graph_ahead_behind(tip, theirs)
            {
                detail.ahead = ahead;
                detail.behind = behind;
            }
        }
        let remote = repo
            .branch_upstream_remote(&format!("refs/heads/{name}"))
            .ok()
            .and_then(|buf| buf.as_str().ok().map(|s| s.to_owned()))
            .unwrap_or_else(|| "origin".to_owned());
        if let Some((default, default_tip)) = default_branch(repo, &remote) {
            detail.merged = name != default
                && tip != default_tip
                && repo.graph_descendant_of(default_tip, tip).unwrap_or(false);
        }
        out.push(RefEntry {
            kind: RefKind::Branch,
            current: branch.is_head(),
            name,
            detail,
        });
    }
    // The checked-out branch first, then by name.
    out.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

fn remotes(repo: &git2::Repository) -> Result<Vec<RefEntry>, GitError> {
    let names = repo.remotes().map_err(git_error)?;
    let mut out = Vec::new();
    for name in names.iter().flatten().flatten() {
        let remote = repo.find_remote(name).map_err(git_error)?;
        out.push(RefEntry {
            kind: RefKind::Remote,
            name: name.to_owned(),
            current: false,
            detail: RefDetail {
                url: remote.url().ok().map(clean_url),
                ..RefDetail::default()
            },
        });
    }
    Ok(out)
}

fn stashes(repo: &mut git2::Repository) -> Result<Vec<RefEntry>, GitError> {
    let mut found = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        found.push((index, message.to_owned(), *oid));
        true
    })
    .map_err(git_error)?;
    Ok(found
        .into_iter()
        .map(|(index, message, oid)| {
            let commit = repo.find_commit(oid).ok();
            RefEntry {
                kind: RefKind::Stash,
                name: format!("stash@{{{index}}}"),
                current: false,
                detail: RefDetail {
                    message: Some(message),
                    time: commit.as_ref().map(|c| c.time().seconds()),
                    commit: Some(CommitId(oid.to_string())),
                    base: commit
                        .as_ref()
                        .and_then(|c| c.parent_id(0).ok())
                        .map(|p| CommitId(p.to_string())),
                    untracked: commit.as_ref().is_some_and(|c| c.parent_count() >= 3),
                    ..RefDetail::default()
                },
            }
        })
        .collect())
}

fn tags(repo: &git2::Repository) -> Result<Vec<RefEntry>, GitError> {
    let names = repo.tag_names(None).map_err(git_error)?;
    let mut out: Vec<RefEntry> = names
        .iter()
        .flatten()
        .flatten()
        .map(|name| {
            let object = repo.revparse_single(&format!("refs/tags/{name}")).ok();
            let commit = object.as_ref().and_then(|o| o.peel_to_commit().ok());
            let annotation = object
                .as_ref()
                .and_then(|o| o.as_tag())
                .and_then(|tag| tag.message().ok().flatten())
                .and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()))
                .map(str::to_owned);
            let message = annotation.or_else(|| {
                commit
                    .as_ref()
                    .and_then(|c| c.summary().ok().flatten().map(str::to_owned))
            });
            RefEntry {
                kind: RefKind::Tag,
                name: name.to_owned(),
                current: false,
                detail: RefDetail {
                    time: commit.as_ref().map(|c| c.time().seconds()),
                    commit: commit.as_ref().map(|c| CommitId(c.id().to_string())),
                    message,
                    ..RefDetail::default()
                },
            }
        })
        .collect();
    // Newest first.
    out.sort_by(|a, b| {
        b.detail
            .time
            .cmp(&a.detail.time)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(out)
}

/// A remote URL as host and path: no scheme, no userinfo, no `.git`.
/// `git@github.com:acme/api.git` and `https://user:token@github.com/acme/api`
/// both become `github.com/acme/api`.
pub(crate) fn clean_url(url: &str) -> String {
    let (rest, scp) = match url.split_once("://") {
        Some((_, rest)) => (rest, false),
        None => (url, true),
    };
    let rest = match rest.split_once('/') {
        // Userinfo can only sit in the authority, before the first `/`.
        Some((authority, path)) => {
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            format!("{host}/{path}")
        }
        None => rest.rsplit_once('@').map_or(rest, |(_, h)| h).to_owned(),
    };
    // scp-like syntax: `user@host:path`.
    let rest = if scp
        && let Some((host, path)) = rest.split_once(':')
        && !host.contains('/')
    {
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        format!("{host}/{path}")
    } else if scp {
        rest.rsplit_once('@')
            .filter(|(user, _)| !user.contains('/'))
            .map_or(rest.clone(), |(_, r)| r.to_owned())
    } else {
        rest
    };
    let rest = rest.trim_end_matches('/');
    rest.strip_suffix(".git").unwrap_or(rest).to_owned()
}

#[cfg(test)]
mod tests {
    use super::clean_url;

    #[test]
    fn urls_lose_scheme_userinfo_and_suffix() {
        assert_eq!(
            clean_url("https://github.com/acme/api.git"),
            "github.com/acme/api"
        );
        assert_eq!(
            clean_url("https://user:token@github.com/acme/api"),
            "github.com/acme/api"
        );
        assert_eq!(
            clean_url("git@github.com:acme/api.git"),
            "github.com/acme/api"
        );
        assert_eq!(
            clean_url("ssh://git@gitlab.com/acme/api.git"),
            "gitlab.com/acme/api"
        );
        assert_eq!(clean_url("/srv/git/api.git"), "/srv/git/api");
    }
}
