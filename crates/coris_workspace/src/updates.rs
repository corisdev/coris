//! Picking a newer release from GitHub's release list, for "Check now" in
//! Settings › General (`014` R8). The request itself is made by the caller;
//! this module only reads the reply.

use coris_settings::UpdateChannel;
use serde::Deserialize;

/// A release newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The release page.
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    #[error("the reply could not be read: {0}")]
    Parse(String),
}

#[derive(Deserialize)]
struct Entry {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    html_url: String,
}

/// The newest release in `json` (GitHub's `GET /repos/{owner}/{repo}/releases`)
/// above `current`, or `None`. Drafts are skipped; Stable also skips
/// pre-releases; a tag that is not semver after one leading `v` is skipped.
pub fn newest(
    json: &str,
    current: &str,
    channel: UpdateChannel,
) -> Result<Option<Release>, UpdateError> {
    let entries: Vec<Entry> =
        serde_json::from_str(json).map_err(|e| UpdateError::Parse(e.to_string()))?;
    let current = parse(current).ok_or_else(|| UpdateError::Parse(format!("version {current}")))?;
    let best = entries
        .into_iter()
        .filter(|e| !e.draft && (channel == UpdateChannel::Preview || !e.prerelease))
        .filter_map(|e| Some((parse(&e.tag_name)?, e.html_url)))
        .filter(|(version, _)| *version > current)
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(best.map(|(version, url)| Release {
        version: version.to_string(),
        url,
    }))
}

fn parse(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, draft: bool, pre: bool) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "draft": draft,
            "prerelease": pre,
            "html_url": format!("https://example.test/{tag}"),
            "name": "ignored",
        })
    }

    fn list(items: &[serde_json::Value]) -> String {
        serde_json::Value::Array(items.to_vec()).to_string()
    }

    #[test]
    fn drafts_are_skipped() {
        let json = list(&[
            release("v2.0.0", true, false),
            release("v1.1.0", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.1.0");
        assert_eq!(found.url, "https://example.test/v1.1.0");
    }

    #[test]
    fn stable_skips_pre_releases_and_preview_counts_them() {
        let json = list(&[
            release("v1.2.0-beta.1", false, true),
            release("v1.1.0", false, false),
        ]);
        let stable = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(stable.version, "1.1.0");
        let preview = newest(&json, "1.0.0", UpdateChannel::Preview)
            .unwrap()
            .unwrap();
        assert_eq!(preview.version, "1.2.0-beta.1");
    }

    #[test]
    fn tags_with_and_without_v_are_read() {
        let json = list(&[
            release("1.3.0", false, false),
            release("v1.2.0", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.3.0");
    }

    #[test]
    fn pre_releases_are_ordered() {
        let json = list(&[release("v0.1.0-alpha.2", false, true)]);
        let found = newest(&json, "0.1.0-alpha.1", UpdateChannel::Preview).unwrap();
        assert_eq!(found.unwrap().version, "0.1.0-alpha.2");
        let json = list(&[
            release("v0.1.0-alpha.2", false, true),
            release("v0.1.0", false, false),
        ]);
        let found = newest(&json, "0.1.0-alpha.1", UpdateChannel::Preview).unwrap();
        assert_eq!(found.unwrap().version, "0.1.0");
    }

    #[test]
    fn tags_that_are_not_semver_are_skipped() {
        let json = list(&[
            release("nightly", false, false),
            release("v1.0.1", false, false),
        ]);
        let found = newest(&json, "1.0.0", UpdateChannel::Stable)
            .unwrap()
            .unwrap();
        assert_eq!(found.version, "1.0.1");
    }

    #[test]
    fn nothing_newer_gives_none() {
        let json = list(&[
            release("v1.0.0", false, false),
            release("v0.9.0", false, false),
        ]);
        assert_eq!(newest(&json, "1.0.0", UpdateChannel::Stable).unwrap(), None);
        assert_eq!(newest("[]", "1.0.0", UpdateChannel::Stable).unwrap(), None);
    }

    #[test]
    fn a_reply_that_is_not_a_list_is_an_error() {
        for reply in ["{\"message\": \"Not Found\"}", "<html>", ""] {
            assert!(matches!(
                newest(reply, "1.0.0", UpdateChannel::Stable),
                Err(UpdateError::Parse(_))
            ));
        }
    }
}
