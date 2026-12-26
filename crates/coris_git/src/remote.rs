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
    let web = Web::of(fetch_url)?;
    let (host, base) = (web.host.as_str(), web.base());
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

/// A remote's repository on its web host: no user, password or SSH port.
struct Web {
    scheme: &'static str,
    host: String,
    /// `owner/repo`, or `group/sub/repo` on GitLab.
    repo: String,
}

impl Web {
    /// `None` for a local path or a `file://` URL.
    fn of(fetch_url: &str) -> Option<Web> {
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
        Some(Web {
            scheme,
            host: host.to_owned(),
            repo: repo.to_owned(),
        })
    }

    fn base(&self) -> String {
        format!("{}://{}/{}", self.scheme, self.host, self.repo)
    }

    fn owner(&self) -> &str {
        self.repo.split('/').next().unwrap_or(&self.repo)
    }
}

/// `owner/repo` of a remote on a web host, for Settings › Git (`031`);
/// `None` for a local path.
pub fn web_repository(fetch_url: &str) -> Option<String> {
    Web::of(fetch_url).map(|web| web.repo)
}

/// The host of a remote on GitHub, as its API is asked, and `owner/repo`
/// (`074` research R3): `github.com` and `*.ghe.com`.
pub(crate) fn on_github(url: &str) -> Option<(String, String)> {
    let web = Web::of(url)?;
    let host = web.host.to_ascii_lowercase();
    let host = match host.as_str() {
        // GitHub's SSH over the HTTPS port.
        "github.com" | "www.github.com" | "ssh.github.com" => "github.com".to_owned(),
        // It goes into a command the user is offered.
        other
            if other.ends_with(".ghe.com")
                && other.starts_with(|c: char| c.is_ascii_alphanumeric())
                && (other.chars()).all(|c| c.is_ascii_alphanumeric() || "-.".contains(c)) =>
        {
            other.to_owned()
        }
        _ => return None,
    };
    (web.repo.split('/').count() == 2).then_some((host, web.repo))
}

/// Where a pull request is opened (`031` R7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forge {
    GitHub,
    GitLab,
}

impl Forge {
    /// GitLab when the host says so, else GitHub (as [`remote_file_url`]).
    pub fn guess(fetch_url: &str) -> Forge {
        match Web::of(fetch_url) {
            Some(web) if web.host.to_ascii_lowercase().contains("gitlab") => Forge::GitLab,
            _ => Forge::GitHub,
        }
    }
}

/// A new pull request page to open (data-model.md `CompareRequest`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareRequest {
    pub provider: Forge,
    /// The fetch URL of the remote the head is pushed to.
    pub source_url: String,
    /// The fetch URL of the remote that receives the pull request.
    pub destination_url: String,
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
}

/// The page, and whether the body fits in it (data-model.md `CompareUrl`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareUrl {
    pub url: String,
    pub body_in_url: bool,
}

/// Longer pages leave the body out (`031` R7).
pub const COMPARE_URL_LIMIT: usize = 8_000;

/// The provider's new pull request page with the fields filled in
/// (contracts/compare-url.md). `None` when a remote is not on a web host.
/// No user, password or token of a remote URL is kept.
pub fn compare_url(request: &CompareRequest) -> Option<CompareUrl> {
    let source = Web::of(&request.source_url)?;
    let destination = Web::of(&request.destination_url)?;
    let branch = |name: &str| {
        name.split('/')
            .map(encode_segment)
            .collect::<Vec<_>>()
            .join("/")
    };
    let page = |body: Option<&str>| -> String {
        match request.provider {
            Forge::GitHub => {
                let head = if source.repo.eq_ignore_ascii_case(&destination.repo)
                    && source.host.eq_ignore_ascii_case(&destination.host)
                {
                    branch(&request.head)
                } else {
                    format!(
                        "{}:{}",
                        encode_segment(source.owner()),
                        branch(&request.head)
                    )
                };
                let mut url = format!(
                    "{}/compare/{}...{head}?expand=1&title={}",
                    destination.base(),
                    branch(&request.base),
                    encode_segment(&request.title)
                );
                if let Some(body) = body {
                    url.push_str(&format!("&body={}", encode_segment(body)));
                }
                url
            }
            Forge::GitLab => {
                let field = |name: &str, value: &str| {
                    format!("merge_request%5B{name}%5D={}", encode_segment(value))
                };
                let mut url = format!(
                    "{}/-/merge_requests/new?{}&{}&{}",
                    source.base(),
                    field("source_branch", &request.head),
                    field("target_branch", &request.base),
                    field("title", &request.title)
                );
                if let Some(body) = body {
                    url.push('&');
                    url.push_str(&field("description", body));
                }
                url
            }
        }
    };
    let full = page(Some(&request.body));
    Some(if full.len() <= COMPARE_URL_LIMIT {
        CompareUrl {
            url: full,
            body_in_url: true,
        }
    } else {
        CompareUrl {
            url: page(None),
            body_in_url: false,
        }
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
    fn the_web_repository_of_a_remote() {
        assert_eq!(
            web_repository("git@github.com:o/r.git").as_deref(),
            Some("o/r")
        );
        assert_eq!(
            web_repository("https://user:token@gitlab.com/g/sub/r.git").as_deref(),
            Some("g/sub/r")
        );
        assert_eq!(web_repository("/srv/git/r.git"), None);
    }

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

    fn request(provider: Forge, source: &str, destination: &str) -> CompareRequest {
        CompareRequest {
            provider,
            source_url: source.into(),
            destination_url: destination.into(),
            head: "agent/refund".into(),
            base: "main".into(),
            title: "Add refunds".into(),
            body: "## What changed\n- 402 & 404".into(),
        }
    }

    #[test]
    fn github_compare_pages_name_the_fork_owner_and_carry_the_fields() {
        let same = compare_url(&request(
            Forge::GitHub,
            "git@github.com:acme/api.git",
            "https://github.com/acme/api",
        ))
        .unwrap();
        assert_eq!(
            same.url,
            "https://github.com/acme/api/compare/main...agent/refund?expand=1\
             &title=Add%20refunds&body=%23%23%20What%20changed%0A-%20402%20%26%20404"
        );
        assert!(same.body_in_url);
        let fork = compare_url(&request(
            Forge::GitHub,
            "ssh://git@github.com:22/me/api.git",
            "https://github.com/acme/api.git",
        ))
        .unwrap();
        assert!(
            fork.url
                .starts_with("https://github.com/acme/api/compare/main...me:agent/refund?"),
            "{}",
            fork.url
        );
        let enterprise = compare_url(&request(
            Forge::GitHub,
            "https://git.corp.example/acme/api",
            "https://git.corp.example/acme/api",
        ))
        .unwrap();
        assert!(
            enterprise
                .url
                .starts_with("https://git.corp.example/acme/api/compare/")
        );
    }

    #[test]
    fn gitlab_pages_open_on_the_source_project() {
        let page = compare_url(&request(
            Forge::GitLab,
            "git@gitlab.com:group/sub/api.git",
            "git@gitlab.com:group/sub/api.git",
        ))
        .unwrap();
        assert_eq!(
            page.url,
            "https://gitlab.com/group/sub/api/-/merge_requests/new?\
             merge_request%5Bsource_branch%5D=agent%2Frefund\
             &merge_request%5Btarget_branch%5D=main\
             &merge_request%5Btitle%5D=Add%20refunds\
             &merge_request%5Bdescription%5D=%23%23%20What%20changed%0A-%20402%20%26%20404"
        );
    }

    #[test]
    fn a_compare_page_keeps_no_credential_and_needs_a_web_host() {
        let page = compare_url(&request(
            Forge::GitHub,
            "https://user:ghp_secret@github.com/acme/api.git",
            "https://user:ghp_secret@github.com/acme/api.git",
        ))
        .unwrap();
        assert!(
            !page.url.contains("secret") && !page.url.contains("user"),
            "{}",
            page.url
        );
        for local in ["/srv/git/api.git", "file:///srv/api.git", "../api"] {
            assert_eq!(compare_url(&request(Forge::GitHub, local, local)), None);
        }
        assert_eq!(
            Forge::guess("git@gitlab.example.com:a/b.git"),
            Forge::GitLab
        );
        assert_eq!(Forge::guess("git@github.com:a/b.git"), Forge::GitHub);
        assert_eq!(Forge::guess("/srv/git/api.git"), Forge::GitHub);
    }

    #[test]
    fn branch_names_are_encoded_and_a_long_body_is_left_out() {
        let mut r = request(
            Forge::GitHub,
            "git@github.com:acme/api.git",
            "git@github.com:acme/api.git",
        );
        r.head = "fix/#12-résumé".into();
        let page = compare_url(&r).unwrap();
        assert!(
            page.url.contains("...fix/%2312-r%C3%A9sum%C3%A9?"),
            "{}",
            page.url
        );
        r.body = "x".repeat(9_000);
        let page = compare_url(&r).unwrap();
        assert!(!page.body_in_url);
        assert!(!page.url.contains("body="));
        assert!(page.url.contains("title=Add%20refunds"));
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
