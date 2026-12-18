//! Whether opening a file suggests installing its language server
//! (`053` research R6, data-model.md `Offer`).

use std::collections::BTreeSet;
use std::path::Path;

use coris_settings::LspSettings;

use crate::defs::{Package, ServerDef, servers_for};
use crate::installer::Presence;

/// What opening a file shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    None,
    /// Whether the package is on the machine is not known yet: check it,
    /// then ask again.
    Check(Package),
    /// "<language> language support is not installed…" with Install.
    Install {
        package: Package,
        language: String,
    },
    /// Go must be installed first; no Install.
    NeedsGo,
    /// No release for this system; only the status bar menu says so.
    NoBuild,
}

/// The offer for `path`, by the rules of data-model.md `Offer`, in order.
pub fn offer_for(
    path: &Path,
    defs: &[ServerDef],
    settings: &LspSettings,
    presence: impl Fn(Package) -> Option<Presence>,
    closed: &BTreeSet<Package>,
    installing: impl Fn(Package) -> bool,
) -> Offer {
    if !settings.auto_download {
        return Offer::None;
    }
    // The first server answers; a declared one means nothing to install.
    let Some(def) = servers_for(defs, path).into_iter().next() else {
        return Offer::None;
    };
    let Some(package) = def.package() else {
        return Offer::None;
    };
    if let Some(own) = settings.servers.get(&def.name)
        && (!own.enabled || own.path.as_deref().is_some_and(|p| !p.is_empty()))
    {
        return Offer::None;
    }
    if installing(package) || closed.contains(&package) {
        return Offer::None;
    }
    match presence(package) {
        None => Offer::Check(package),
        Some(Presence::Found { .. }) => Offer::None,
        Some(Presence::Missing { .. }) => Offer::Install {
            package,
            language: def.language.clone(),
        },
        Some(Presence::NeedsGo) => Offer::NeedsGo,
        Some(Presence::NoBuild) => Offer::NoBuild,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defs::definitions;
    use crate::installer::Origin;
    use coris_settings::LspServerSettings;

    const MISSING: Presence = Presence::Missing {
        runtime_missing: false,
    };

    fn offer(file: &str, settings: &LspSettings, presence: Option<Presence>) -> Offer {
        let (defs, _) = definitions(settings);
        offer_for(
            Path::new(file),
            &defs,
            settings,
            |_| presence.clone(),
            &BTreeSet::new(),
            |_| false,
        )
    }

    fn server(settings: &mut LspSettings, name: &str, entry: LspServerSettings) {
        settings.servers.insert(name.into(), entry);
    }

    #[test]
    fn a_missing_server_is_offered_with_the_files_language() {
        let settings = LspSettings::default();
        assert_eq!(
            offer("/w/App.tsx", &settings, Some(MISSING)),
            Offer::Install {
                package: Package::TypeScript,
                language: "TypeScript".into()
            }
        );
        assert_eq!(
            offer("/w/site.css", &settings, Some(MISSING)),
            Offer::Install {
                package: Package::VscodeLangservers,
                language: "CSS".into()
            }
        );
    }

    #[test]
    fn rule_1_downloads_off_offers_nothing() {
        let settings = LspSettings {
            auto_download: false,
            ..Default::default()
        };
        assert_eq!(offer("/w/a.py", &settings, Some(MISSING)), Offer::None);
    }

    #[test]
    fn rule_2_a_declared_server_for_the_file_offers_nothing() {
        let mut settings = LspSettings::default();
        server(
            &mut settings,
            "deno",
            LspServerSettings {
                command: Some("deno".into()),
                extensions: vec!["ts".into()],
                ..Default::default()
            },
        );
        assert_eq!(offer("/w/a.ts", &settings, Some(MISSING)), Offer::None);
    }

    #[test]
    fn rule_3_no_known_server_offers_nothing() {
        assert_eq!(
            offer("/w/README.md", &LspSettings::default(), Some(MISSING)),
            Offer::None
        );
    }

    #[test]
    fn rule_4_a_server_turned_off_everywhere_offers_nothing() {
        let mut settings = LspSettings::default();
        server(
            &mut settings,
            "pyright",
            LspServerSettings {
                enabled: false,
                ..Default::default()
            },
        );
        assert_eq!(offer("/w/a.py", &settings, Some(MISSING)), Offer::None);
    }

    #[test]
    fn rule_5_a_path_of_its_own_offers_nothing() {
        let mut settings = LspSettings::default();
        server(
            &mut settings,
            "pyright",
            LspServerSettings {
                path: Some("/opt/pyright".into()),
                ..Default::default()
            },
        );
        assert_eq!(offer("/w/a.py", &settings, Some(MISSING)), Offer::None);
    }

    #[test]
    fn rule_6_found_installing_or_closed_offers_nothing() {
        let settings = LspSettings::default();
        let found = Presence::Found {
            program: "/usr/bin/x".into(),
            version: None,
            origin: Origin::Path,
        };
        assert_eq!(offer("/w/a.py", &settings, Some(found)), Offer::None);
        let (defs, _) = definitions(&settings);
        let ask = |closed: &BTreeSet<Package>, installing: bool| {
            offer_for(
                Path::new("/w/a.py"),
                &defs,
                &settings,
                |_| Some(MISSING),
                closed,
                |_| installing,
            )
        };
        assert_eq!(ask(&BTreeSet::new(), true), Offer::None);
        assert_eq!(ask(&BTreeSet::from([Package::Pyright]), false), Offer::None);
        // Closing another package changes nothing for this one.
        assert!(matches!(
            ask(&BTreeSet::from([Package::Yaml]), false),
            Offer::Install { .. }
        ));
    }

    #[test]
    fn rule_7_the_presence_decides() {
        let settings = LspSettings::default();
        assert_eq!(
            offer("/w/main.go", &settings, None),
            Offer::Check(Package::Gopls)
        );
        assert_eq!(
            offer("/w/main.go", &settings, Some(Presence::NeedsGo)),
            Offer::NeedsGo
        );
        assert_eq!(
            offer("/w/a.rs", &settings, Some(Presence::NoBuild)),
            Offer::NoBuild
        );
    }
}
