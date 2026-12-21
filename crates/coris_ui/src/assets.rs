//! Assets the window draws: the icons beyond the default component set, and
//! the Codicons and Material icons of `crate::icons`.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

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
        Trash,
        X,
        MessagesSquare,
        ArrowUpRight,
        CornerDownLeft,
        GitMerge,
        FoldVertical,
        CheckCheck,
        GitCompare,
        Sparkles,
        ChevronsUpDown,
        ChevronsDownUp,
        MessageSquare,
        Terminal,
        Shield,
        Bot,
        Square,
        CircleDashed,
        Globe,
        FileText,
        ListFilter,
        CopyMinus,
        Wrench,
        Clock,
        OctagonAlert,
        CircleQuestionMark,
        Server,
        RotateCw,
        Zap,
        Pin,
        Circle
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

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName;

    use super::Assets;

    #[test]
    fn the_remove_cross_of_quotes_attachments_and_the_queue_loads() {
        let loaded = Assets.load(&IconName::X.path()).expect("loads");
        assert!(loaded.is_some_and(|svg| !svg.is_empty()));
    }

    /// `019`: the status bar's language server item and its menu.
    #[test]
    fn the_language_server_icons_load() {
        for icon in [
            IconName::Zap,
            IconName::LoaderCircle,
            IconName::ChevronRight,
        ] {
            let loaded = Assets.load(&icon.path()).expect("loads");
            assert!(loaded.is_some_and(|svg| !svg.is_empty()), "{}", icon.path());
        }
    }

    #[test]
    fn the_tasks_views_icons_load() {
        for icon in [
            IconName::ListFilter,
            IconName::RefreshCw,
            IconName::CopyMinus,
            IconName::Play,
            IconName::Sparkles,
            IconName::Ellipsis,
            IconName::Square,
            IconName::Wrench,
            IconName::LoaderCircle,
            IconName::File,
        ] {
            let loaded = Assets.load(&icon.path()).expect("loads");
            assert!(loaded.is_some_and(|svg| !svg.is_empty()), "{}", icon.path());
        }
    }
}
