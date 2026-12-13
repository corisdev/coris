//! Assets the window draws: the Coris mark and the icons beyond the default
//! component set, and the Codicons and Material icons of `crate::icons`.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

/// The two-tone Coris mark for dark surfaces, from `assets/brand/`.
pub const MARK_SVG: &[u8] = include_bytes!("../../../assets/brand/coris-mark.svg");

// Icons the shell uses that the default component bundle does not embed.
gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        SquareSlash,
        MicOff,
        ListTree,
        List,
        Cloud,
        GitCommitHorizontal,
        Hand,
        Code,
        ClipboardList,
        Dot,
        RotateCcwClock,
        Gauge,
        GitBranch,
        Lock,
        CloudDownload,
        Scissors,
        Pencil,
        Trash
    ]
);

/// The component icons plus [`ExtraIcons`].
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(data) = crate::icons::load(path) {
            return Ok(Some(data));
        }
        if let Some(data) = ExtraIcons.load(path)? {
            return Ok(Some(data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = crate::icons::list(path)
            .into_iter()
            .map(Into::into)
            .collect();
        paths.extend(ExtraIcons.list(path)?);
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(paths)
    }
}
