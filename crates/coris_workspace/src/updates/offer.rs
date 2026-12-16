//! A newer release, what the update is doing with it, and the user's choices
//! about versions (`045` data-model.md).

use serde::{Deserialize, Serialize};

use super::InstallKind;

/// One file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetRef {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// A release newer than the running version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Semver, without `v`.
    pub version: String,
    /// The release page, for "Release notes" and announce-only installs.
    pub page_url: String,
    /// The asset of this install; `None` makes the offer announce-only.
    pub asset: Option<AssetRef>,
    /// `SHA256SUMS.txt`.
    pub sums: Option<AssetRef>,
    /// `SHA256SUMS.txt.minisig`.
    pub signature: Option<AssetRef>,
}

impl Offer {
    /// The install can download and apply it: it updates itself and the
    /// release has its asset, the list and the list's signature.
    pub fn installable(&self, kind: &InstallKind) -> bool {
        kind.self_updates()
            && self.asset.is_some()
            && self.sums.is_some()
            && self.signature.is_some()
    }
}

/// What the update is doing, for the banner and the Updates row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    #[default]
    Idle,
    /// A request for the release list is out; `manual` for "Check now".
    Checking { manual: bool },
    /// A manual check found nothing newer.
    UpToDate,
    /// A manual check did not get an answer.
    CheckFailed(String),
    /// A newer version: `download` when this install can fetch it and waits
    /// for the user's Download (switch Off); otherwise a link only.
    Available { offer: Offer, download: bool },
    Downloading {
        offer: Offer,
        received: u64,
        total: u64,
    },
    /// Verified and kept in the ready folder.
    Ready { offer: Offer },
    /// `retry`: tried again at the next interval (cut off, hash, disk);
    /// otherwise the version is never offered again.
    Failed {
        version: String,
        reason: String,
        retry: bool,
    },
}

/// What a finished check leads to.
pub struct CheckContext<'a> {
    pub kind: &'a InstallKind,
    /// "Install updates automatically".
    pub auto: bool,
    pub manual: bool,
}

impl UpdateState {
    /// The state after a check that found `found` (`None`: nothing newer,
    /// or a version the record hides).
    pub fn after_check(found: Option<Offer>, cx: &CheckContext) -> Self {
        match found {
            None if cx.manual => Self::UpToDate,
            None => Self::Idle,
            Some(offer) if !offer.installable(cx.kind) => Self::Available {
                offer,
                download: false,
            },
            Some(offer) if cx.auto => Self::Downloading {
                total: offer.asset.as_ref().map_or(0, |a| a.size),
                offer,
                received: 0,
            },
            Some(offer) => Self::Available {
                offer,
                download: true,
            },
        }
    }

    /// The version this state is about, if any.
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Available { offer, .. }
            | Self::Downloading { offer, .. }
            | Self::Ready { offer } => Some(&offer.version),
            Self::Failed { version, .. } => Some(version),
            _ => None,
        }
    }

    /// "Skip this version": back to idle; `true` when a ready copy must be
    /// deleted.
    pub fn skipped(&self) -> (Self, bool) {
        (Self::Idle, matches!(self, Self::Ready { .. }))
    }
}

/// How long the banner's × hides a version.
pub const DISMISS_MS: i64 = 24 * 60 * 60 * 1000;

/// The user's choices about versions and the last check; one row of the
/// state database (`update_state`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateRecord {
    /// Hidden until a newer version ships.
    pub skipped: Option<String>,
    /// The banner of this version is hidden until the time (Unix ms).
    pub dismissed: Option<(String, i64)>,
    /// Failed verification for good, or did not start; never offered again.
    pub failed: Option<String>,
    /// Unix ms of the last check that reached GitHub.
    pub last_checked: Option<i64>,
}

impl UpdateRecord {
    /// An automatic check does not offer a skipped or failed version; a
    /// manual one ("Check now") offers a skipped one but never a failed one.
    pub fn suppresses(&self, version: &str, manual: bool) -> bool {
        self.failed.as_deref() == Some(version)
            || (!manual && self.skipped.as_deref() == Some(version))
    }

    /// The banner of `version` stays hidden at `now`.
    pub fn banner_hidden(&self, version: &str, now: i64) -> bool {
        self.dismissed
            .as_ref()
            .is_some_and(|(v, until)| v == version && now < *until)
    }

    /// Forgets the skip and the dismissal of any version but `version`.
    pub fn for_new_version(&mut self, version: &str) {
        if self.skipped.as_deref().is_some_and(|v| v != version) {
            self.skipped = None;
        }
        if self.dismissed.as_ref().is_some_and(|(v, _)| v != version) {
            self.dismissed = None;
        }
    }

    pub fn dismiss(&mut self, version: &str, now: i64) {
        self.dismissed = Some((version.to_owned(), now + DISMISS_MS));
    }

    pub fn skip(&mut self, version: &str) {
        self.skipped = Some(version.to_owned());
        self.dismissed = None;
    }

    /// Records a failure; one that is retried records nothing.
    pub fn fail(&mut self, version: &str, retry: bool) {
        if !retry {
            self.failed = Some(version.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::updates::AnnounceReason;

    fn asset(name: &str) -> Option<AssetRef> {
        Some(AssetRef {
            name: name.into(),
            url: format!("https://example.test/{name}"),
            size: 42,
        })
    }

    fn offer(version: &str) -> Offer {
        Offer {
            version: version.into(),
            page_url: format!("https://example.test/v{version}"),
            asset: asset("coris.AppImage"),
            sums: asset("SHA256SUMS.txt"),
            signature: asset("SHA256SUMS.txt.minisig"),
        }
    }

    fn image() -> InstallKind {
        InstallKind::AppImage {
            path: PathBuf::from("/a/Coris.AppImage"),
        }
    }

    #[test]
    fn dismissed_hides_the_banner_for_24_hours() {
        let mut record = UpdateRecord::default();
        record.dismiss("1.1.0", 1_000);
        assert!(record.banner_hidden("1.1.0", 1_000));
        assert!(record.banner_hidden("1.1.0", 1_000 + DISMISS_MS - 1));
        assert!(!record.banner_hidden("1.1.0", 1_000 + DISMISS_MS));
        assert!(!record.banner_hidden("1.2.0", 1_000));
        // Dismissing only hides the banner: the version is still offered.
        assert!(!record.suppresses("1.1.0", false));
    }

    #[test]
    fn skipped_hides_until_newer() {
        let mut record = UpdateRecord::default();
        record.skip("1.1.0");
        assert!(record.suppresses("1.1.0", false));
        record.for_new_version("1.1.0");
        assert!(record.suppresses("1.1.0", false));
        record.for_new_version("1.2.0");
        assert_eq!(record.skipped, None);
        assert!(!record.suppresses("1.2.0", false));
    }

    #[test]
    fn failed_is_never_offered() {
        let mut record = UpdateRecord::default();
        record.fail("1.1.0", false);
        assert!(record.suppresses("1.1.0", false));
        assert!(record.suppresses("1.1.0", true));
        record.for_new_version("1.2.0");
        assert!(record.suppresses("1.1.0", true));
        assert!(!record.suppresses("1.2.0", false));
    }

    #[test]
    fn a_retry_failure_is_offered_again() {
        let mut record = UpdateRecord::default();
        record.fail("1.1.0", true);
        assert_eq!(record.failed, None);
        assert!(!record.suppresses("1.1.0", false));
    }

    #[test]
    fn check_now_ignores_dismissed_and_skipped() {
        let mut record = UpdateRecord::default();
        record.skip("1.1.0");
        assert!(!record.suppresses("1.1.0", true));
        record.dismiss("1.1.0", 0);
        assert!(!record.suppresses("1.1.0", true));
    }

    #[test]
    fn skip_deletes_the_ready_copy_dismiss_keeps_it() {
        let ready = UpdateState::Ready {
            offer: offer("1.1.0"),
        };
        assert_eq!(ready.skipped(), (UpdateState::Idle, true));
        let available = UpdateState::Available {
            offer: offer("1.1.0"),
            download: true,
        };
        assert_eq!(available.skipped(), (UpdateState::Idle, false));
        let mut record = UpdateRecord::default();
        record.dismiss("1.1.0", 0);
        assert!(record.dismissed.is_some());
        record.skip("1.1.0");
        assert_eq!(record.dismissed, None);
    }

    #[test]
    fn a_check_leads_to_the_state_of_the_table() {
        let kind = image();
        let auto = CheckContext {
            kind: &kind,
            auto: true,
            manual: false,
        };
        assert_eq!(UpdateState::after_check(None, &auto), UpdateState::Idle);
        assert_eq!(
            UpdateState::after_check(Some(offer("1.1.0")), &auto),
            UpdateState::Downloading {
                offer: offer("1.1.0"),
                received: 0,
                total: 42
            }
        );
        let manual_off = CheckContext {
            kind: &kind,
            auto: false,
            manual: true,
        };
        assert_eq!(
            UpdateState::after_check(None, &manual_off),
            UpdateState::UpToDate
        );
        assert_eq!(
            UpdateState::after_check(Some(offer("1.1.0")), &manual_off),
            UpdateState::Available {
                offer: offer("1.1.0"),
                download: true
            }
        );
        // Announce-only: a link, whatever the switch says.
        let told = InstallKind::Announce(AnnounceReason::SystemPackage);
        let cx = CheckContext {
            kind: &told,
            auto: true,
            manual: false,
        };
        assert_eq!(
            UpdateState::after_check(Some(offer("1.1.0")), &cx),
            UpdateState::Available {
                offer: offer("1.1.0"),
                download: false
            }
        );
        // A release without its signature: a link too.
        let mut unsigned = offer("1.1.0");
        unsigned.signature = None;
        assert_eq!(
            UpdateState::after_check(Some(unsigned.clone()), &auto),
            UpdateState::Available {
                offer: unsigned,
                download: false
            }
        );
    }

    #[test]
    fn a_record_reads_with_unknown_and_missing_fields() {
        let record: UpdateRecord =
            serde_json::from_str(r#"{"skipped":"1.1.0","later":true}"#).unwrap();
        assert_eq!(record.skipped.as_deref(), Some("1.1.0"));
        assert_eq!(record.last_checked, None);
    }
}
