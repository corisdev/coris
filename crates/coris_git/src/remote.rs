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
