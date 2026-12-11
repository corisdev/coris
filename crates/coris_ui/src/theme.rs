//! Design tokens, taken from the One Dark Pro theme.
//!
//! Each constant names the VS Code theme key it comes from, so the palette
//! can be traced back to `themes/OneDark-Pro.json` in Binaryify/OneDark-Pro.
//! The values follow the token table in the design repository's README
//! (`corisdev/coris-design`), which wins where the two differ.
//! Loading themes from files arrives with milestone M7.
//!
//! The whole token table is kept, including tokens the shell does not draw
//! yet, so it can be compared with the design line by line.
#![allow(dead_code)]

use gpui_kit::{Pixels, Rgba, px, rgb};

/// `editor.background`: chat, editor, terminal, the active tab.
pub const BACKGROUND: u32 = 0x282c34;
/// `sideBar.background`: title bar, sidebars, tab bar, status bar.
pub const PANEL: u32 = 0x21252b;
/// `input.background`: inputs and command blocks.
pub const SUNKEN: u32 = 0x1d1f23;
/// `list.hoverBackground`: chips, buttons, hovered rows.
pub const ELEVATED: u32 = 0x2c313a;
/// `list.inactiveSelectionBackground`: the selected row, the user's message.
pub const SELECTED: u32 = 0x323842;
/// `editorGroup.border`: dividers between regions.
pub const BORDER: u32 = 0x181a1f;
/// `panel.border`: outlines of buttons, chips and cards.
pub const BORDER_STRONG: u32 = 0x3e4452;
/// `editor.foreground`: text.
pub const FOREGROUND: u32 = 0xabb2bf;
/// `activityBar.foreground`: the active tab, emphasis.
pub const FOREGROUND_BRIGHT: u32 = 0xd7dae0;
/// `statusBar.foreground`: secondary text.
pub const MUTED: u32 = 0x9da5b4;
/// `gitDecoration.ignoredResourceForeground`: ignored files, idle dots.
pub const SUBTLE: u32 = 0x636b78;
/// `editorLineNumber.foreground`.
pub const LINE_NUMBER: u32 = 0x495162;
/// Syntax comment: code comments, set in italic.
pub const COMMENT: u32 = 0x7f848e;
/// `textLink.foreground`: links, focus, the user's own commits.
pub const PRIMARY: u32 = 0x61afef;
/// Syntax number, the theme's orange: agent activity and approvals.
pub const AGENT: u32 = 0xd19a66;
/// Syntax string, the theme's green: added, passed, language server on.
pub const SUCCESS: u32 = 0x98c379;
/// Syntax type, the theme's yellow: modified, warnings.
pub const WARNING: u32 = 0xe5c07b;
/// Syntax variable, the theme's red: deleted, errors.
pub const DANGER: u32 = 0xe06c75;
/// Syntax keyword: keywords, an extra graph lane.
pub const PURPLE: u32 = 0xc678dd;
/// Approval card: `AGENT` mixed into `BACKGROUND`.
pub const APPROVAL_BACKGROUND: u32 = 0x38322f;
pub const APPROVAL_BORDER: u32 = 0x7d6347;
/// Tinted rows, solid mixes into `BACKGROUND`: an added line.
pub const ADDED_BACKGROUND: u32 = 0x2f3a33;
/// Tinted rows: a removed line, or a line with an error.
pub const REMOVED_BACKGROUND: u32 = 0x3d2f35;

pub const UI_FONT: &str = "Inter";
pub const MONO_FONT: &str = "JetBrains Mono";
/// Used when `UI_FONT` is not installed.
pub const UI_FONT_FALLBACK: &str = ".SystemUIFont";
/// Used when `MONO_FONT` is not installed, per platform.
pub const MONO_FONT_FALLBACK: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};

// Shell sizes in pixels, as in the design canvas.
pub const TITLE_BAR_HEIGHT: f32 = 40.;
pub const TAB_BAR_HEIGHT: f32 = 36.;
pub const STATUS_BAR_HEIGHT: f32 = 26.;
pub const ROW_HEIGHT: f32 = 26.;
/// Compact rows: the change list.
pub const ROW_HEIGHT_COMPACT: f32 = 22.;
/// Rows of a tool-call card.
pub const CARD_ROW_HEIGHT: f32 = 32.;
pub const LEFT_SIDEBAR_WIDTH: f32 = 264.;
pub const RIGHT_SIDEBAR_WIDTH: f32 = 320.;
pub const CHAT_MAX_WIDTH: f32 = 760.;
/// The user's message bubble.
pub const MESSAGE_MAX_WIDTH: f32 = 520.;
/// The command field in the title bar.
pub const COMMAND_FIELD_WIDTH: f32 = 420.;
/// Below this the window may clip; no responsive layout is required.
pub const WINDOW_MIN_WIDTH: f32 = 1180.;
pub const WINDOW_MIN_HEIGHT: f32 = 720.;
/// Size the window opens at, the design canvas.
pub const WINDOW_WIDTH: f32 = 1440.;
pub const WINDOW_HEIGHT: f32 = 900.;
pub const MARK_SIZE: f32 = 22.;

// Corner radii.
pub const RADIUS_CHIP: f32 = 4.;
pub const RADIUS_BUTTON: f32 = 6.;
pub const RADIUS_CARD: f32 = 8.;
pub const RADIUS_BUBBLE: f32 = 10.;
pub const RADIUS_COMPOSER: f32 = 12.;

// Type: Inter 13/20 for the interface, JetBrains Mono 13/21 for code.
/// The letter in the permission-mode badge.
pub const TEXT_BADGE: f32 = 10.;
pub const TEXT_XS: f32 = 11.;
pub const TEXT_SM: f32 = 12.;
pub const TEXT_TAB: f32 = 12.5;
pub const TEXT_BASE: f32 = 13.;
pub const TEXT_MESSAGE: f32 = 14.;
pub const TEXT_INPUT: f32 = 15.;
pub const TEXT_TITLE: f32 = 16.;
pub const LINE_HEIGHT_MESSAGE: f32 = 22.;
pub const LINE_HEIGHT_CODE: f32 = 21.;

pub fn color(token: u32) -> Rgba {
    rgb(token)
}

/// A size token as GPUI pixels.
pub fn size(token: f32) -> Pixels {
    px(token)
}
