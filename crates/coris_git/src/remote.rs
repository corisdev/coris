//! Who commits in a repository and where it fetches and pushes (`026`):
//! reads with `git2`; the writes are in `repo.rs`, through the `git` CLI.

use git2::ConfigLevel;

use crate::status::git_error;
use crate::{GitError, Identity, IdentityValue, RemoteInfo};

pub(crate) fn identity(repo: &git2::Repository) -> Result<Identity, GitError> {
    let config = repo.config().map_err(git_error)?;
    Ok(identity_from(&config))
}

fn identity_from(config: &git2::Config) -> Identity {
    let read = |key: &str| match config.get_entry(key) {
        Ok(entry) => IdentityValue {
            value: entry.value().ok().map(str::to_owned),
            local: matches!(entry.level(), ConfigLevel::Local | ConfigLevel::Worktree),
        },
        Err(_) => IdentityValue::default(),
    };
    Identity {
        name: read("user.name"),
        email: read("user.email"),
    }
}

pub(crate) fn remotes(repo: &git2::Repository) -> Result<Vec<RemoteInfo>, GitError> {
    let names: Vec<String> = repo
        .remotes()
        .map_err(git_error)?
        .iter()
        .filter_map(|name| name.ok().flatten())
        .map(str::to_owned)
        .collect();
    let tracked = repo
        .head()
        .ok()
        .filter(|h| h.is_branch())
        .and_then(|h| h.shorthand().ok().map(str::to_owned))
        .and_then(|branch| {
            repo.config()
                .ok()?
                .get_string(&format!("branch.{branch}.remote"))
                .ok()
        })
        .filter(|name| names.contains(name));
    let default = tracked.or_else(|| names.iter().find(|n| *n == "origin").cloned());
    names
        .iter()
        .map(|name| {
            let remote = repo.find_remote(name).map_err(git_error)?;
            Ok(RemoteInfo {
                name: name.clone(),
                fetch_url: remote.url().unwrap_or_default().to_owned(),
                push_url: remote.pushurl().ok().flatten().map(str::to_owned),
                default: default.as_ref() == Some(name),
            })
        })
        .collect()
}

/// `url` with the password of its user part hidden:
/// `https://user:secret@host/x` reads `https://user:•••@host/x`.
pub fn mask_url(url: &str) -> String {
    let Some(start) = url.find("://").map(|i| i + 3) else {
        return url.to_owned();
    };
    let end = url[start..].find('/').map_or(url.len(), |i| start + i);
    let authority = &url[start..end];
    let Some(at) = authority.rfind('@') else {
        return url.to_owned();
    };
    let Some(colon) = authority[..at].find(':') else {
        return url.to_owned();
    };
    format!(
        "{}{}:•••{}",
        &url[..start],
        &authority[..colon],
        &url[start + at..]
    )
}

/// The web page of file `rel` at `commit` on the host the remote
/// `fetch_url` points to, with lines `first..=last` (1-based) marked
/// (`057` FR-007). GitHub's form is the default; GitLab, Bitbucket and
/// Gitea (Codeberg, Forgejo) have their own. `None` when the remote is not
/// on a web host: a local path or a `file://` URL.
pub fn remote_file_url(
    fetch_url: &str,
    commit: &str,
    rel: &std::path::Path,
    (first, last): (usize, usize),
) -> Option<String> {
    let url = fetch_url.trim();
    if url.starts_with("file://")
        || url.starts_with('/')
        || url.starts_with('.')
        || std::path::Path::new(url).is_absolute()
    {
        return None;
    }
    let clean = crate::refs::clean_url(url);
    let (authority, repo) = clean.split_once('/')?;
    // An SSH port is not the web server's.
    let host = match url.split_once("://") {
        Some(("http" | "https", _)) => authority,
        _ => authority.split(':').next().unwrap_or(authority),
    };
    if !host.contains('.') || repo.is_empty() {
        return None;
    }
    let scheme = if url.starts_with("http://") {
        "http"
    } else {
        "https"
    };
    let base = format!("{scheme}://{host}/{repo}");
    let path = rel
        .components()
        .map(|c| encode_segment(&c.as_os_str().to_string_lossy()))
        .collect::<Vec<_>>()
        .join("/");
    let lower = host.to_ascii_lowercase();
    let one = first == last;
    Some(if lower.contains("gitlab") {
        let lines = if one {
            format!("L{first}")
        } else {
            format!("L{first}-{last}")
        };
        format!("{base}/-/blob/{commit}/{path}#{lines}")
    } else if lower == "bitbucket.org" {
        let lines = if one {
            format!("{first}")
        } else {
            format!("{first}:{last}")
        };
        format!("{base}/src/{commit}/{path}#lines-{lines}")
    } else if lower == "codeberg.org" || lower.contains("gitea") || lower.contains("forgejo") {
        let lines = if one {
            format!("L{first}")
        } else {
            format!("L{first}-L{last}")
        };
        format!("{base}/src/commit/{commit}/{path}#{lines}")
    } else {
        let lines = if one {
            format!("L{first}")
        } else {
            format!("L{first}-L{last}")
        };
        format!("{base}/blob/{commit}/{path}#{lines}")
    })
}

/// One path segment of a URL, percent-encoded but for the unreserved
/// characters.
fn encode_segment(segment: &str) -> String {
    let mut out = String::new();
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_url_hides_only_a_password() {
        assert_eq!(
            mask_url("https://u:p@example.com/x.git"),
            "https://u:•••@example.com/x.git"
        );
        assert_eq!(
            mask_url("https://u@example.com/x.git"),
            "https://u@example.com/x.git"
        );
        assert_eq!(mask_url("git@example.com:x.git"), "git@example.com:x.git");
        assert_eq!(mask_url("https://h/a:b@c"), "https://h/a:b@c");
        assert_eq!(mask_url("ssh://u:p@h"), "ssh://u:•••@h");
    }

    #[test]
    fn remote_file_urls_follow_each_host() {
        use std::path::Path;
        let rel = Path::new("src").join("my file.rs");
        let url = |remote: &str, lines| super::remote_file_url(remote, "abc123", &rel, lines);
        assert_eq!(
            url("git@github.com:acme/api.git", (3, 3)).as_deref(),
            Some("https://github.com/acme/api/blob/abc123/src/my%20file.rs#L3")
        );
        assert_eq!(
            url("https://user:token@github.com/acme/api", (3, 7)).as_deref(),
            Some("https://github.com/acme/api/blob/abc123/src/my%20file.rs#L3-L7")
        );
        assert_eq!(
            url("ssh://git@gitlab.com:2222/group/sub/api.git", (3, 7)).as_deref(),
            Some("https://gitlab.com/group/sub/api/-/blob/abc123/src/my%20file.rs#L3-7")
        );
        assert_eq!(
            url("git@bitbucket.org:acme/api.git", (3, 7)).as_deref(),
            Some("https://bitbucket.org/acme/api/src/abc123/src/my%20file.rs#lines-3:7")
        );
        assert_eq!(
            url("https://codeberg.org/acme/api.git", (5, 5)).as_deref(),
            Some("https://codeberg.org/acme/api/src/commit/abc123/src/my%20file.rs#L5")
        );
        assert_eq!(
            url("http://git.example.com:8080/acme/api", (1, 1)).as_deref(),
            Some("http://git.example.com:8080/acme/api/blob/abc123/src/my%20file.rs#L1")
        );
        assert_eq!(url("/srv/git/api.git", (1, 1)), None);
        assert_eq!(url("file:///srv/git/api.git", (1, 1)), None);
        assert_eq!(url("../api", (1, 1)), None);
    }

    #[test]
    fn identity_says_which_values_the_repository_sets() {
        let dir = tempfile::tempdir().unwrap();
        let global = dir.path().join("global");
        let local = dir.path().join("local");
        std::fs::write(
            &global,
            "[user]\n\tname = Global\n\temail = g@example.com\n",
        )
        .unwrap();
        std::fs::write(&local, "[user]\n\temail = l@example.com\n").unwrap();
        let mut config = git2::Config::new().unwrap();
        config
            .add_file(&global, ConfigLevel::Global, false)
            .unwrap();
        let only_global = identity_from(&config);
        assert_eq!(only_global.name.value.as_deref(), Some("Global"));
        assert!(!only_global.name.local);
        config.add_file(&local, ConfigLevel::Local, false).unwrap();
        let both = identity_from(&config);
        assert_eq!(both.email.value.as_deref(), Some("l@example.com"));
        assert!(both.email.local);
        assert!(!both.name.local);
        let empty = identity_from(&git2::Config::new().unwrap());
        assert_eq!(empty.name, IdentityValue::default());
    }
}
