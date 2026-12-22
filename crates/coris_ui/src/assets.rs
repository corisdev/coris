//! Assets the window draws: the Codicons and Material icons of
//! `crate::icons`, and Codicons in place of the Lucide icons that kit
//! components draw by themselves (063 R3).

use std::borrow::Cow;

use gpui_kit::assets::IconNamed as _;
use gpui_kit::component::IconName;
use gpui_kit::{AssetSource, Result, SharedString};

use crate::icons::Codicon;

/// The icons the kit's dialog, button and input ask for, by the kit's own
/// name, and the Codicon drawn instead (`specs/063-codicons/contracts/icons.md`).
/// The only place the app names a kit icon: the `no_lucide` test allows it here.
const KIT_ICONS: [(IconName, Codicon); 15] = [
    (IconName::Close, Codicon::Close),
    (IconName::Check, Codicon::Check),
    (IconName::Loader, Codicon::Loading),
    (IconName::Plus, Codicon::Add),
    (IconName::Minus, Codicon::Remove),
    (IconName::Asterisk, Codicon::Regex),
    (IconName::CaseSensitive, Codicon::CaseSensitive),
    (IconName::ChevronDown, Codicon::ChevronDown),
    (IconName::ChevronLeft, Codicon::ChevronLeft),
    (IconName::ChevronRight, Codicon::ChevronRight),
    (IconName::Copy, Codicon::Copy),
    (IconName::Eye, Codicon::Eye),
    (IconName::EyeOff, Codicon::EyeClosed),
    (IconName::File, Codicon::File),
    (IconName::Replace, Codicon::Replace),
];

/// The Codicon to draw for a kit icon path, if it is one.
fn kit_icon(path: &str) -> Option<Codicon> {
    KIT_ICONS
        .iter()
        .find(|(name, _)| name.clone().path().as_ref() == path)
        .map(|(_, icon)| *icon)
}

/// The window's asset source: no Lucide icon is served (spec 063 FR-007).
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = kit_icon(path) {
            return Ok(crate::icons::load(&icon.path()));
        }
        Ok(crate::icons::load(path))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(crate::icons::list(path)
            .into_iter()
            .chain(
                KIT_ICONS
                    .iter()
                    .map(|(name, _)| name.clone().path().to_string()),
            )
            .filter(|p| p.starts_with(path))
            .map(Into::into)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconNamed as _;

    use super::{Assets, IconName, KIT_ICONS};

    /// 063 US2: the icons kit components draw come out as Codicons.
    #[test]
    fn kit_icons_load_as_codicons() {
        for (name, icon) in KIT_ICONS {
            let path = name.path();
            let loaded = Assets.load(&path).expect("loads").expect("served");
            let codicon = crate::icons::load(&icon.path()).expect("embedded");
            assert_eq!(loaded, codicon, "{path}");
        }
    }

    /// 063 FR-007: a Lucide icon outside the table is not served.
    #[test]
    fn no_other_lucide_icon_is_served() {
        let loaded = Assets.load(&IconName::Github.path()).expect("loads");
        assert!(loaded.is_none());
    }

    /// 063 SC-001: the app names no Lucide icon; only the table above names
    /// the kit's icons, to replace them.
    #[test]
    fn no_lucide() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let roots = [manifest.join("src"), manifest.join("../coris/src")];
        let mut found = Vec::new();
        let mut dirs: Vec<std::path::PathBuf> = roots.to_vec();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).expect("reads").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("src/assets.rs")
                {
                    let text = std::fs::read_to_string(&path).expect("reads");
                    for (n, line) in text.lines().enumerate() {
                        let named = line
                            .match_indices("IconName")
                            .any(|(i, _)| !line[i + "IconName".len()..].starts_with('d'));
                        if named {
                            found.push(format!("{}:{}", path.display(), n + 1));
                        }
                    }
                }
            }
        }
        assert!(found.is_empty(), "Lucide icons named at {found:?}");
    }
}
