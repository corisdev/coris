//! Icons of the VS Code look: Codicons for the interface and the Material
//! Icon Theme for files and folders (`assets/icons/README.md`).
//!
//! Codicons are single-colour shapes drawn with `svg()`, so they take the
//! text colour. Material icons carry their own colours and are drawn as
//! images.

mod material_table;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use gpui_kit::{Img, Styled as _, Svg, img, px, svg};

use crate::theme::{self, color, size};

/// The Codicons the window draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codicon {
    Add,
    Archive,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    Book,
    CaseSensitive,
    Check,
    CheckAll,
    ChevronDown,
    ChevronRight,
    ClearAll,
    Close,
    Cloud,
    CloudUpload,
    CollapseAll,
    DiffMultiple,
    Discard,
    Ellipsis,
    Exclude,
    ExpandAll,
    Files,
    GitBranch,
    GitCommit,
    GitCompare,
    GitStash,
    GoToFile,
    Graph,
    History,
    LayoutSidebarLeft,
    LayoutSidebarLeftOff,
    LayoutSidebarRight,
    LayoutSidebarRightOff,
    ListFlat,
    ListSelection,
    ListTree,
    Loading,
    Map,
    MapFilled,
    NewFile,
    NewFolder,
    PreserveCase,
    Refresh,
    Regex,
    Remove,
    Replace,
    ReplaceAll,
    Repo,
    RunAll,
    Search,
    SourceControl,
    Sparkle,
    Sync,
    Tag,
    Unfold,
    Watch,
    WholeWord,
    Worktree,
}

macro_rules! codicons {
    ($($variant:ident => $name:literal),* $(,)?) => {
        impl Codicon {
            /// The Codicon's own name, which is also its file name.
            pub fn name(self) -> &'static str {
                match self { $(Codicon::$variant => $name),* }
            }
        }

        const CODICON_SVGS: &[(&str, &[u8])] = &[
            $(($name, include_bytes!(concat!("../../../../assets/icons/codicons/", $name, ".svg")))),*
        ];
    };
}

codicons! {
    Add => "add",
    Archive => "archive",
    ArrowDown => "arrow-down",
    ArrowLeft => "arrow-left",
    ArrowRight => "arrow-right",
    ArrowUp => "arrow-up",
    Book => "book",
    CaseSensitive => "case-sensitive",
    Check => "check",
    CheckAll => "check-all",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    ClearAll => "clear-all",
    Close => "close",
    Cloud => "cloud",
    CloudUpload => "cloud-upload",
    CollapseAll => "collapse-all",
    DiffMultiple => "diff-multiple",
    Discard => "discard",
    Ellipsis => "ellipsis",
    Exclude => "exclude",
    ExpandAll => "expand-all",
    Files => "files",
    GitBranch => "git-branch",
    GitCommit => "git-commit",
    GitCompare => "git-compare",
    GitStash => "git-stash",
    GoToFile => "go-to-file",
    Graph => "type-hierarchy-sub",
    History => "history",
    LayoutSidebarLeft => "layout-sidebar-left",
    LayoutSidebarLeftOff => "layout-sidebar-left-off",
    LayoutSidebarRight => "layout-sidebar-right",
    LayoutSidebarRightOff => "layout-sidebar-right-off",
    ListFlat => "list-flat",
    ListSelection => "list-selection",
    ListTree => "list-tree",
    Loading => "loading",
    Map => "map",
    MapFilled => "map-filled",
    NewFile => "new-file",
    NewFolder => "new-folder",
    PreserveCase => "preserve-case",
    Refresh => "refresh",
    Regex => "regex",
    Remove => "remove",
    Replace => "replace",
    ReplaceAll => "replace-all",
    Repo => "repo",
    RunAll => "run-all",
    Search => "search",
    SourceControl => "source-control",
    Sparkle => "sparkle",
    Sync => "sync",
    Tag => "tag",
    Unfold => "unfold",
    Watch => "watch",
    WholeWord => "whole-word",
    Worktree => "worktree",
}

const CODICON_PREFIX: &str = "icons/codicons/";
const MATERIAL_PREFIX: &str = "icons/material/";

/// A Codicon at `px_size` pixels in the colour `token`. An SVG does not take
/// the text colour of its parent, so the colour is given here.
pub fn codicon(icon: Codicon, px_size: f32, token: u32) -> Svg {
    svg()
        .path(format!("{CODICON_PREFIX}{}.svg", icon.name()))
        .size(px(px_size))
        .flex_shrink_0()
        .text_color(color(token))
}

/// A Material icon, by name, at the tree's icon size.
pub fn material(name: &str) -> Img {
    img(format!("{MATERIAL_PREFIX}{name}.svg"))
        .size(size(theme::TREE_ICON_SIZE))
        .flex_shrink_0()
}

/// The bytes of an embedded icon asset, or `None` when `path` is not one.
///
/// Material SVGs are drawn as images, which GPUI rasterises at the SVG's own
/// size; they are given a size four times the largest drawn so that they
/// stay sharp on high-density screens.
pub fn load(path: &str) -> Option<Cow<'static, [u8]>> {
    if let Some(name) = path
        .strip_prefix(CODICON_PREFIX)
        .and_then(|p| p.strip_suffix(".svg"))
    {
        return CODICON_SVGS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, bytes)| Cow::Borrowed(*bytes));
    }
    let name = path
        .strip_prefix(MATERIAL_PREFIX)
        .and_then(|p| p.strip_suffix(".svg"))?;
    let bytes = MATERIAL.svgs.get(name)?;
    let text = std::str::from_utf8(bytes).ok()?;
    let sized = text.replacen("<svg ", "<svg width=\"64\" height=\"64\" ", 1);
    Some(Cow::Owned(sized.into_bytes()))
}

/// The asset paths of every embedded icon, for `AssetSource::list`.
pub fn list(prefix: &str) -> Vec<String> {
    CODICON_SVGS
        .iter()
        .map(|(n, _)| format!("{CODICON_PREFIX}{n}.svg"))
        .chain(
            material_table::SVGS
                .iter()
                .map(|(n, _)| format!("{MATERIAL_PREFIX}{n}.svg")),
        )
        .filter(|p| p.starts_with(prefix))
        .collect()
}

struct Material {
    svgs: HashMap<&'static str, &'static [u8]>,
    extensions: HashMap<&'static str, &'static str>,
    file_names: HashMap<&'static str, &'static str>,
    folders: HashMap<&'static str, &'static str>,
    folders_open: HashMap<&'static str, &'static str>,
    roots: HashMap<&'static str, &'static str>,
    roots_open: HashMap<&'static str, &'static str>,
}

static MATERIAL: LazyLock<Material> = LazyLock::new(|| {
    use material_table as t;
    let map = |rows: &[(&'static str, &'static str)]| rows.iter().copied().collect();
    Material {
        svgs: t::SVGS.iter().copied().collect(),
        extensions: map(t::EXTENSIONS),
        file_names: map(t::FILE_NAMES),
        folders: map(t::FOLDER_NAMES),
        folders_open: map(t::FOLDER_NAMES_OPEN),
        roots: map(t::ROOT_NAMES),
        roots_open: map(t::ROOT_NAMES_OPEN),
    }
});

/// The Material icon of a file, from its name, as VS Code picks it: the
/// exact file name first, then the longest matching extension
/// (`foo.test.ts` tries `test.ts` before `ts`).
pub fn file_icon(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    let m = &*MATERIAL;
    if let Some(icon) = m.file_names.get(lower.as_str()) {
        return icon;
    }
    let mut rest = lower.as_str();
    while let Some(dot) = rest.find('.') {
        rest = &rest[dot + 1..];
        if let Some(icon) = m.extensions.get(rest) {
            return icon;
        }
    }
    material_table::DEFAULT_FILE
}

/// The Material icon of a folder, open or closed, from its name.
pub fn folder_icon(folder_name: &str, open: bool) -> &'static str {
    let lower = folder_name.to_lowercase();
    let m = &*MATERIAL;
    let (map, fallback) = if open {
        (&m.folders_open, material_table::DEFAULT_FOLDER_OPEN)
    } else {
        (&m.folders, material_table::DEFAULT_FOLDER)
    };
    map.get(lower.as_str()).copied().unwrap_or(fallback)
}

/// The Material icon of a workspace folder's root row.
pub fn root_icon(folder_name: &str, open: bool) -> &'static str {
    let lower = folder_name.to_lowercase();
    let m = &*MATERIAL;
    let (map, fallback) = if open {
        (&m.roots_open, material_table::DEFAULT_ROOT_OPEN)
    } else {
        (&m.roots, material_table::DEFAULT_ROOT)
    };
    map.get(lower.as_str()).copied().unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_pick_their_icon_like_vs_code() {
        assert_eq!(file_icon("main.rs"), "rust");
        assert_eq!(file_icon("App.tsx"), "react_ts");
        assert_eq!(file_icon("Cargo.toml"), "toml");
        assert_eq!(file_icon("Cargo.lock"), "lock");
        assert_eq!(file_icon("package.json"), "nodejs");
        assert_eq!(file_icon("types.d.ts"), "typescript-def");
        assert_eq!(file_icon("README"), "readme");
        assert_eq!(file_icon("no-extension-at-all"), "file");
        assert_eq!(file_icon("archive.unknownext"), "file");
    }

    #[test]
    fn folders_have_named_icons_with_open_variants() {
        assert_eq!(folder_icon("src", false), "folder-src");
        assert_eq!(folder_icon("SRC", true), "folder-src-open");
        assert_eq!(folder_icon("whatever", false), "folder");
        assert_eq!(folder_icon("whatever", true), "folder-open");
        assert_eq!(root_icon("api", true), "folder-root-open");
    }

    #[test]
    fn every_icon_name_resolves_to_embedded_bytes() {
        for name in ["rust", "react_ts", "folder-src-open", "folder-root", "file"] {
            let bytes = load(&format!("{MATERIAL_PREFIX}{name}.svg")).expect(name);
            assert!(bytes.starts_with(b"<svg width=\"64\""), "{name} is sized");
        }
        for (_, icon) in material_table::EXTENSIONS
            .iter()
            .chain(material_table::FILE_NAMES)
            .chain(material_table::FOLDER_NAMES)
            .chain(material_table::FOLDER_NAMES_OPEN)
        {
            assert!(MATERIAL.svgs.contains_key(icon), "{icon} is not embedded");
        }
        let codicon = load("icons/codicons/source-control.svg").expect("codicon");
        assert!(codicon.starts_with(b"<svg"));
        assert_eq!(Codicon::SourceControl.name(), "source-control");
    }
}
