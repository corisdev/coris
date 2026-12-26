//! Design tokens, taken from the One Dark Pro theme.
//!
//! Each constant names the VS Code theme key it comes from, so the palette
//! can be traced back to `themes/OneDark-Pro.json` in Binaryify/OneDark-Pro.
//! The values follow the token table in the design repository's README
//! (`shoaldev/shoal-design`), which wins where the two differ.
//! They are the default theme's; [`color`] gives the same token in the theme
//! in use (`themes`).
//!
//! The whole token table is kept, including tokens the shell does not draw
//! yet, so it can be compared with the design line by line.
#![allow(dead_code)]

use gpui_kit::{FontFeatures, Length, Pixels, Rgba, px, relative, rgb};

use crate::themes::{metrics, shown};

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
/// The label, icon or tick on a filled accent ([`fill`]).
pub const ON_FILL: u32 = 0xffffff;

/// The background of a button, badge or ticked box filled with `accent`: a
/// deeper shade of it, so [`ON_FILL`] reads on it at 4.5:1 or better. The
/// design drew the panel color on the accent itself, which was hard to read
/// (user feedback 2026-12-17). Any other color is returned as it is.
pub const fn fill(accent: u32) -> u32 {
    match accent {
        PRIMARY => 0x4470c4,
        AGENT => 0xa85a14,
        SUCCESS => 0x35803f,
        DANGER => 0xb83a44,
        other => other,
    }
}
/// Approval card: `AGENT` mixed into `BACKGROUND`.
pub const APPROVAL_BACKGROUND: u32 = 0x38322f;
pub const APPROVAL_BORDER: u32 = 0x7d6347;
/// The card of the agent's plan (`069`, `PlanReview.dc.html`): the lines a
/// long plan is cut at, the fade over the last ones, the menu of ways to
/// approve and the column of list markers.
pub const PLAN_CUT_LINES: usize = 12;
pub const PLAN_FADE_HEIGHT: f32 = 40.;
pub const PLAN_MENU_WIDTH: f32 = 330.;
pub const PLAN_MARKER_WIDTH: f32 = 14.;
pub const PLAN_CHANGE_BAR: f32 = 2.;
pub const PLAN_REMOVED_OPACITY: f32 = 0.8;
/// The plan's title in its tab, and the comments under a part.
pub const PLAN_TITLE_TEXT: f32 = 17.;
pub const PLAN_COMMENT_INSET: f32 = 22.;
/// Tinted rows, solid mixes into `BACKGROUND`: an added line.
pub const ADDED_BACKGROUND: u32 = 0x2f3a33;
/// Tinted rows: a removed line, or a line with an error.
pub const REMOVED_BACKGROUND: u32 = 0x3d2f35;
/// A line with an error: `DANGER` at 10% over `BACKGROUND` (`019` US2.1).
pub const ERROR_LINE_BACKGROUND: u32 = 0x3a323a;
/// Background of a search match, with `FOREGROUND_BRIGHT` text (`Search.dc.html`).
pub const MATCH_HIGHLIGHT: u32 = 0x5c4a2a;

/// The system's interface font, "System UI" in the settings.
pub const UI_FONT_FALLBACK: &str = ".SystemUIFont";
/// The system's code font, "System monospace" in the settings.
pub const MONO_FONT_FALLBACK: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else {
    "DejaVu Sans Mono"
};

// Shell sizes in pixels, as in the design canvas.
pub const TITLE_BAR_HEIGHT: f32 = 40.;
pub const TAB_BAR_HEIGHT: Dense = Dense(36., 30.);
pub const STATUS_BAR_HEIGHT: f32 = 26.;
pub const ROW_HEIGHT: Dense = Dense(26., 22.);
/// Compare attempts (`066` US2): the row labels, each attempt's column,
/// and the least height of the three-way view.
pub const COMPARE_LABEL_WIDTH: f32 = 80.;
pub const COMPARE_COLUMN_WIDTH: f32 = 150.;
pub const COMPARE_VIEW_HEIGHT: f32 = 320.;
/// Compact rows: the change list.
pub const ROW_HEIGHT_COMPACT: f32 = 22.;
/// Rows of a tool-call card.
pub const CARD_ROW_HEIGHT: Dense = Dense(32., 26.);
/// The default widths; a drag changes them (`coris_workspace::PanelRange`).
pub const LEFT_SIDEBAR_WIDTH: f32 = coris_workspace::SESSIONS_PANEL.default;
pub const RIGHT_SIDEBAR_WIDTH: f32 = coris_workspace::RIGHT_PANEL.default;
/// The transcript and composer column, at most (`037`).
pub const CHAT_MAX_WIDTH: f32 = 960.;
/// The user's message bubble, at most this share of the column (`048`).
pub const USER_BUBBLE_MAX_SHARE: f32 = 0.85;
/// The command field in the title bar.
pub const COMMAND_FIELD_WIDTH: f32 = 420.;
/// Below this the window may clip; no responsive layout is required.
pub const WINDOW_MIN_WIDTH: f32 = 1180.;
pub const WINDOW_MIN_HEIGHT: f32 = 720.;
/// Size the window opens at, the design canvas.
pub const WINDOW_WIDTH: f32 = 1440.;
pub const WINDOW_HEIGHT: f32 = 900.;
/// A new window opens this far right and down from the active one (`036`).
pub const NEW_WINDOW_OFFSET: f32 = 24.;

// Spacing: gaps, paddings and margins. The design puts them on a 2 px step
// (`Tokens.dc.html`); the few off-step values are the ones `Main.dc.html` draws.
pub const SPACE_2: f32 = 2.;
pub const SPACE_4: f32 = 4.;
/// Off the step: inside chips (`.chip` gap) and count badges, as in `Main.dc.html`.
pub const SPACE_5: f32 = 5.;
pub const SPACE_6: f32 = 6.;
/// Off the step: the horizontal padding of `.chip` in `Main.dc.html`.
pub const SPACE_7: f32 = 7.;
pub const SPACE_8: f32 = 8.;
pub const SPACE_10: f32 = 10.;
pub const SPACE_12: f32 = 12.;
pub const SPACE_14: f32 = 14.;
pub const SPACE_16: f32 = 16.;
pub const SPACE_18: f32 = 18.;
pub const SPACE_20: f32 = 20.;
pub const SPACE_24: f32 = 24.;
/// "From" and "To" of a message between sessions (`089`).
pub const MESSAGE_WHO_WIDTH: f32 = 36.;
/// The card of a split (`090`): the numbers of its parts, its menus, the
/// height from which the parts scroll and the lines a prompt grows to while
/// it is changed. The last two are not in the design.
pub const SPLIT_NUMBER_WIDTH: f32 = 12.;
/// The narrowest a part's title gets before its agent moves under it.
pub const SPLIT_TITLE_WIDTH: f32 = 140.;
pub const SPLIT_MENU_WIDTH: f32 = 250.;
pub const SPLIT_PARTS_HEIGHT: f32 = 460.;
pub const SPLIT_EDIT_LINES: usize = 14;

// Sizes of small parts.
/// The macOS window buttons, from the window's top-left corner, centred in the title bar.
pub const WINDOW_BUTTONS_X: f32 = 12.;
pub const WINDOW_BUTTONS_Y: f32 = 13.;
/// The title bar's workspace switcher and command field, the composer's input line.
pub const FIELD_HEIGHT: f32 = 26.;
/// Buttons and fields: composer controls, permission choices, the search field.
pub const CONTROL_HEIGHT: f32 = 28.;
/// Square icon buttons in the composer.
pub const ICON_BUTTON_SIZE: f32 = 28.;
pub const SEND_BUTTON_SIZE: f32 = 30.;
pub const ICON_SIZE: f32 = 17.;

// Chat details (`ChatDetails.dc.html`).
/// A message toolbar button: Copy, Edit.
pub const MESSAGE_TOOL_WIDTH: f32 = 24.;
pub const MESSAGE_TOOL_HEIGHT: f32 = 22.;
pub const MESSAGE_TOOL_RADIUS: f32 = 4.;
/// An image attached in the composer or shown in a sent message.
pub const THUMBNAIL_WIDTH: f32 = 64.;
pub const THUMBNAIL_HEIGHT: f32 = 48.;
pub const THUMBNAIL_RADIUS: f32 = 6.;
/// The round "×" on a thumbnail's corner, `top: -6px; right: -6px`.
pub const THUMBNAIL_REMOVE_SIZE: f32 = 16.;
pub const THUMBNAIL_REMOVE_OFFSET: f32 = 6.;
pub const THUMBNAIL_REMOVE_ICON: f32 = 11.;
/// The blue bar on the left of a quote.
pub const QUOTE_BAR_WIDTH: f32 = 3.;
/// A skill token in the composer (`#c678dd` on 15% of itself).
pub const SKILL_TOKEN_BACKGROUND_ALPHA: f32 = 0.15;
/// A sent message not yet accepted by the agent.
pub const OPACITY_SENDING: f32 = 0.60;
/// The head of a collapsed long message.
pub const OPACITY_COLLAPSED: f32 = 0.55;
/// Entries above a compaction divider.
pub const OPACITY_COMPACTED: f32 = 0.70;
/// How long the check stays after Copy, in milliseconds.
pub const COPY_CHECK_MS: u64 = 1500;
/// The settings icon in the title bar.
pub const TITLE_BAR_ICON_SIZE: f32 = 18.;
pub const CHIP_HEIGHT: f32 = 20.;
/// The "Approve" state chip of a session.
pub const STATE_CHIP_HEIGHT: f32 = 18.;
/// Round count badges and the permission-mode letter.
pub const BADGE_SIZE: f32 = 16.;
pub const BADGE_MIN_WIDTH: f32 = 18.;
/// Activity and language-server dots.
pub const DOT_SIZE: f32 = 7.;
pub const DOT_SIZE_SMALL: f32 = 6.;
/// The active tab's line and the selected session's bar.
pub const INDICATOR_THICKNESS: f32 = 2.;
/// The bar beside lines the agent wrote, in the open file.
pub const AGENT_LINE_BAR_WIDTH: f32 = 3.;
/// What the marks of tests take after that bar, in a file that has tests:
/// where one starts from the left edge, and its size (`077`).
pub const TEST_MARKS_WIDTH: f32 = 18.;
pub const TEST_MARK_LEFT: f32 = 6.;
pub const TEST_MARK_SIZE: f32 = 15.;
/// `DANGER` over the line that failed a test.
pub const FAILED_LINE_OPACITY: f32 = 0.10;
/// The bar beside lines changed since the last commit.
pub const LINE_CHANGE_BAR_WIDTH: f32 = 3.;
pub const TERMINAL_TAB_BAR_HEIGHT: Dense = Dense(30., 26.);
/// The terminal's tabs when they are on its left or right.
pub const TERMINAL_TABS_WIDTH: f32 = 180.;
/// The longest folder name on a terminal's chip in the bar.
pub const TERMINAL_CHIP_FOLDER_WIDTH: f32 = 160.;
/// The header of a pane in the split view (`011`).
pub const PANE_HEADER_HEIGHT: Dense = Dense(30., 26.);
/// The share of the center column's width an edge drop zone takes.
pub const DROP_ZONE_SHARE: f32 = 0.25;
/// The opacity of the primary tint over a drop zone a session is dragged over.
pub const DROP_ZONE_ALPHA: f32 = 0.15;
/// The left, right and bottom part of a group a dropped tab splits to
/// (`EditorDetails.dc.html` card 2).
pub const GROUP_DROP_SHARE: f32 = 0.3;
/// Settings screen (`007`, `Settings.dc.html`): the navigation column.
pub const SETTINGS_NAV_WIDTH: f32 = 180.;
pub const SETTINGS_NAV_ROW_HEIGHT: f32 = 30.;
pub const SETTINGS_NAV_PADDING_TOP: f32 = 10.;
/// The content area's padding and the gap between its sections.
pub const SETTINGS_CONTENT_PADDING_Y: f32 = 20.;
pub const SETTINGS_CONTENT_PADDING_X: f32 = 28.;
pub const SETTINGS_SECTION_GAP: f32 = 22.;
pub const SETTINGS_HEADING_SIZE: f32 = 16.;
/// The description line under a section heading.
pub const SETTINGS_DESCRIPTION_LINE_HEIGHT: f32 = 20.;
/// One row of the agents table and its fixed columns.
pub const AGENT_ROW_HEIGHT: f32 = 44.;
pub const AGENT_NAME_WIDTH: f32 = 100.;
pub const AGENT_CLI_WIDTH: f32 = 60.;
pub const AGENT_STATE_WIDTH: f32 = 70.;
pub const TERMINAL_CURSOR_WIDTH: f32 = 8.;
pub const TERMINAL_CURSOR_HEIGHT: f32 = 16.;
/// The breadcrumb bar above the open file.
pub const PATH_BAR_HEIGHT: f32 = 28.;
pub const GUTTER_WIDTH: f32 = 34.;
pub const PROBLEMS_FILTER_WIDTH: f32 = 300.;
/// A line of PROBLEMS that says why there are none, the "servers are off"
/// line and its `.btn`.
pub const PROBLEMS_ROW_HEIGHT: Dense = Dense(26., 22.);
pub const PROBLEMS_OFF_HEIGHT: f32 = 40.;
pub const PROBLEMS_BUTTON_HEIGHT: f32 = 28.;
/// Settings › Language servers (`019` US9): a folder row and its name and
/// language columns, and a server row.
pub const LSP_PAGE_FOLDER_ROW_HEIGHT: f32 = 44.;
/// Wider than the design's 60 so real folder names fit; a longer one ends
/// in an ellipsis.
pub const LSP_PAGE_NAME_WIDTH: f32 = 220.;
pub const LSP_PAGE_LANGUAGE_WIDTH: f32 = 90.;
pub const LSP_PAGE_SERVER_ROW_HEIGHT: f32 = 40.;
/// The Installed card's version and size columns (`053`), so rows line up.
pub const LSP_PAGE_VERSION_WIDTH: f32 = 90.;
pub const LSP_PAGE_SIZE_WIDTH: f32 = 70.;
/// The right sidebar (`Main.dc.html` @ `fc62caf`): the view's title row, the
/// icon bar at the bottom and one of its icon buttons.
pub const SIDEBAR_TITLE_HEIGHT: Dense = Dense(35., 30.);
pub const SIDEBAR_ICON_BAR_HEIGHT: Dense = Dense(36., 30.);
pub const SIDEBAR_ICON_BUTTON_WIDTH: f32 = 32.;
pub const SIDEBAR_ICON_SIZE: f32 = 17.;
/// The count badge on the Source Control icon.
pub const SIDEBAR_BADGE_SIZE: f32 = 14.;
pub const TEXT_SIDEBAR_BADGE: f32 = 9.5;
/// Section headers of a view ("Changes", "Repositories").
pub const SECTION_HEADER_HEIGHT: f32 = 22.;
/// Trees of the right sidebar: row height, indent per level, where depth 0
/// starts, the twisty's box and the icons.
pub const TREE_ROW_HEIGHT: f32 = 22.;
pub const TREE_INDENT: f32 = 8.;
pub const TREE_INSET: f32 = 4.;
pub const TREE_TWISTY_SIZE: f32 = 16.;
pub const TREE_CHEVRON_SIZE: f32 = 14.;
pub const TREE_ICON_SIZE: f32 = 16.;
/// The indent guides and the dot on a folder holding changes.
pub const INDENT_GUIDE: u32 = 0x323842;
pub const CHANGE_DOT_OPACITY: f32 = 0.7;
/// A progress bar that does not move (`016`).
pub const PROGRESS_STILL_OPACITY: f32 = 0.4;
/// A search match line: where its text starts.
pub const SEARCH_LINE_INSET: f32 = 48.;
/// The change list: where a file row's name starts, and the status letter's column.
pub const CHANGE_ROW_INSET: f32 = 34.;
pub const CHANGE_STATUS_WIDTH: f32 = 12.;
/// The git panel: where a group header starts.
/// The Changes tab's primary button (Commit, Sync Changes, Publish Branch),
/// as VS Code's `button.*` colours under One Dark Pro.
pub const BUTTON_BACKGROUND: u32 = 0x404754;
pub const BUTTON_HOVER: u32 = 0x4d5565;
pub const BUTTON_FOREGROUND: u32 = 0xffffff;
pub const GIT_GROUP_INSET: f32 = 20.;
/// Square icon buttons in the git panel's rows and headers.
pub const ICON_BUTTON_SIZE_SMALL: f32 = 22.;
/// Icons inside small icon buttons.
pub const ICON_SIZE_SMALL: f32 = 15.;
/// The branch name in a repository header, in the code font, and the
/// branch and sync icons beside it.
pub const TEXT_BRANCH: f32 = 11.5;
pub const BRANCH_ICON_SIZE: f32 = 13.;
/// A repository's header row in the Changes section.
pub const REPO_HEADER_HEIGHT: f32 = 24.;
/// A disabled button: the same colors, faded. Not in the design.
pub const DISABLED_OPACITY: f32 = 0.5;
/// The most of a list in a dialog; it scrolls (`072`).
pub const DIALOG_LIST_HEIGHT: f32 = 240.;
/// Dialogs (`Dialogs.dc.html`): width, and width with the error details open.
pub const DIALOG_WIDTH: f32 = 440.;
pub const DIALOG_WIDTH_WIDE: f32 = 520.;
/// The question after a change (`FolderContents.dc.html`, card 4), and the
/// columns of its page (card 9): name, agent and place.
pub const CONTENTS_DIALOG_WIDTH: f32 = 500.;
pub const CONTENTS_NAME: f32 = 128.;
pub const CONTENTS_AGENT: f32 = 92.;
pub const CONTENTS_PLACE: f32 = 178.;
pub const CONTENTS_ROW: f32 = 28.;
/// The bar over the page's groups while something waits for a yes.
pub const CONTENTS_BAR: u32 = 0x38322f;
pub const CONTENTS_BAR_BORDER: u32 = APPROVAL_BORDER;
/// The circle holding a dialog's level icon, and the icon in it.
pub const DIALOG_ICON_SIZE: f32 = 32.;
pub const DIALOG_ICON_GLYPH: f32 = 18.;
pub const RADIUS_DIALOG: f32 = 12.;
pub const TEXT_DIALOG_TITLE: f32 = 15.;
/// The body text of a dialog: 13 at a line height of 1.55.
pub const DIALOG_LINE_HEIGHT: f32 = 20.;
/// The raw output of the error dialog scrolls past this height.
pub const DIALOG_DETAILS_MAX_HEIGHT: f32 = 240.;
/// The field of the typed confirmation.
pub const DIALOG_INPUT_HEIGHT: f32 = 30.;
/// The destructive button while the typed text does not match.
pub const DIALOG_DISABLED_OPACITY: f32 = 0.45;
/// The focus ring of a dialog button: its width, and its distance.
pub const FOCUS_RING: f32 = 2.;
/// The backdrop of a dialog: black at 50%.
pub const OVERLAY_OPACITY: f32 = 0.5;
/// The round icon of the info and confirm levels, and of the warning level.
pub const PRIMARY_TINT: u32 = 0x2d3b4d;
pub const WARNING_TINT: u32 = 0x3b372d;

/// Toasts (`Notifications.dc.html`): the stack bottom right.
pub const TOAST_WIDTH: f32 = 340.;
pub const TOAST_MIN_HEIGHT: f32 = 40.;
pub const TOAST_ICON: f32 = 16.;
pub const RADIUS_TOAST: f32 = 8.;

/// The commit graph (`SourceControl.dc.html`): header and row heights, the
/// graph column and its lanes, the text columns and the action bar.
pub const GRAPH_HEADER_HEIGHT: f32 = 26.;
pub const GRAPH_ROW_HEIGHT: Dense = Dense(28., 24.);
pub const GRAPH_CELL_WIDTH: f32 = 64.;
pub const GRAPH_LANE_SPACING: f32 = 18.;
pub const GRAPH_LANE_X: f32 = 12.;
pub const GRAPH_DOT_RADIUS: f32 = 4.5;
pub const GRAPH_LINE_WIDTH: f32 = 2.;
/// The ring of the page color around a dot.
pub const GRAPH_DOT_RING: f32 = 1.5;
pub const GRAPH_AUTHOR_WIDTH: f32 = 110.;
pub const GRAPH_DATE_WIDTH: f32 = 84.;
pub const GRAPH_COMMIT_WIDTH: f32 = 64.;
pub const GRAPH_ROW_PADDING: f32 = 8.;
pub const GRAPH_TOOLBAR_HEIGHT: f32 = 38.;
/// The details row that opens under a clicked commit.
pub const GRAPH_DETAILS_HEIGHT: f32 = 178.;
pub const GRAPH_COMMIT_MENU_WIDTH: f32 = 290.;
/// Where the first level of the details row's file tree starts.
pub const GRAPH_TREE_INSET: f32 = 8.;
pub const GRAPH_CHECKBOX: f32 = 14.;
/// Not in the design: the Find bar between the toolbar and the header
/// (`specs/023-graph-git-operations`).
pub const GRAPH_FIND_HEIGHT: f32 = 32.;
/// The find bar over a terminal (`071`): as wide as fits its counter.
pub const TERMINAL_FIND_WIDTH: f32 = 420.;
pub const TERMINAL_FIND_COUNT_WIDTH: f32 = 84.;
/// The find bar of a file (`010` US5): its width, what is right of its
/// fields, and the button that shows Replace.
pub const FILE_FIND_WIDTH: f32 = 460.;
pub const FILE_FIND_SIDE_WIDTH: f32 = 176.;
pub const FILE_FIND_CHEVRON_WIDTH: f32 = 18.;
/// The bar at the left of the current Find match.
pub const GRAPH_FIND_MARK: f32 = 2.;
/// The toolbar lists (`specs/024-graph-stashes-tags`): Repo, Branches and
/// Tags, Stashes.
pub const GRAPH_LIST_REPO_WIDTH: f32 = 300.;
pub const GRAPH_LIST_WIDTH: f32 = 340.;
pub const GRAPH_LIST_STASH_WIDTH: f32 = 400.;
/// The filter field on top of a toolbar list, on `SUNKEN`.
pub const GRAPH_FILTER_HEIGHT: f32 = 26.;
pub const RADIUS_FILTER: f32 = 5.;
/// The hint under a toolbar list.
pub const TEXT_GRAPH_HINT: f32 = 11.5;
/// A stash row's lane and chip.
pub const STASH_LANE: u32 = COMMENT;
/// The dot in the middle of a stash row's hollow node.
pub const GRAPH_STASH_DOT_CORE: f32 = 1.6;
pub const RADIUS_CHECKBOX: f32 = 3.;
pub const GRAPH_DETAILS_STRIP: f32 = 34.;

/// Interactive Rebase (`InteractiveRebase.dc.html`, `025`): the header's
/// padding, a row and its dot, lane and action chip, the id column, the
/// header chips, the notices and the footer.
pub const REBASE_HEADER_TOP: f32 = 16.;
pub const REBASE_HEADER_BOTTOM: f32 = 14.;
pub const REBASE_HEADER_X: f32 = 20.;
pub const REBASE_ROW_HEIGHT: f32 = 38.;
pub const REBASE_DOT: f32 = 16.;
pub const REBASE_DOT_BORDER: f32 = 2.;
/// The lane line's left edge in a row.
pub const REBASE_LANE_X: f32 = 17.;
pub const REBASE_ACTION_WIDTH: f32 = 92.;
pub const REBASE_ACTION_HEIGHT: f32 = 26.;
pub const REBASE_ID_WIDTH: f32 = 64.;
pub const REBASE_HEADER_CHIP: f32 = 24.;
pub const REBASE_LABEL_CHIP: f32 = 18.;
pub const REBASE_NOTICE_HEIGHT: f32 = 34.;
pub const REBASE_NOTICE: u32 = BADGE_INFO;
pub const REBASE_FOOTER_HEIGHT: f32 = 48.;
/// Not in the design: the Message field under a reword or squash group.
pub const REBASE_MESSAGE_INSET: f32 = 140.;
/// The action colors: pick, reword, edit, squash and fixup, drop.
pub const REBASE_PICK: u32 = FOREGROUND;
pub const REBASE_REWORD: u32 = PRIMARY;
pub const REBASE_EDIT: u32 = WARNING;
pub const REBASE_MELD: u32 = PURPLE;
pub const REBASE_DROP: u32 = DANGER;
pub const GRAPH_FILE_INDENT: f32 = 30.;
pub const TEXT_GRAPH_HEADER: f32 = 11.;
pub const GRAPH_HEADER_TRACKING: f32 = 0.06;

// Corner radii.
pub const RADIUS_CHIP: f32 = 4.;
pub const RADIUS_BUTTON: f32 = 6.;
pub const RADIUS_CARD: f32 = 8.;
/// `Tokens.dc.html` calls 10 "input"; `Main.dc.html` uses it for the user's message bubble.
pub const RADIUS_INPUT: f32 = 10.;
/// The composer box, as drawn in `Main.dc.html`.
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

// Agent sessions (027, research R15). Colours reuse the tokens above.

/// Lines of a tool call's output or diff before "… n more lines".
pub const TOOL_OUTPUT_LINES: usize = 200;
/// The notice boxes (stopped, disconnected, failure).
pub const NOTICE_PADDING: f32 = 10.;
/// The number hint on a permission button.
pub const NUMBER_HINT_SIZE: f32 = 16.;
/// The narrowest an option list or its preview gets before they stack.
pub const QUESTION_LIST_MIN: f32 = 220.;
/// The widest the notice above the composer of a reopened session gets.
pub const REOPEN_NOTICE_WIDTH: f32 = 420.;
/// The "↓ New messages" pill.
pub const NEW_MESSAGES_PILL_HEIGHT: f32 = 26.;
/// Expanding and collapsing fade, in milliseconds.
pub const FADE_MS: u64 = 120;
/// The streaming caret.
pub const CARET_WIDTH: f32 = 7.;
/// The new session draft (`NewSession.dc.html`): the heading, the toolbar
/// of pickers on the composer, its pills and menus, and the send button.
pub const DRAFT_HEADING_SIZE: f32 = 22.;
pub const DRAFT_HEADING_GAP: f32 = 44.;
pub const DRAFT_TOOLBAR_HEIGHT: f32 = 34.;
pub const DRAFT_PILL_HEIGHT: f32 = 26.;
pub const DRAFT_PILL_PADDING: f32 = 9.;
pub const DRAFT_MENU_WIDTH: f32 = 400.;
pub const DRAFT_MENU_MAX_HEIGHT: f32 = 360.;
pub const DRAFT_SEND_SIZE: f32 = 28.;
/// The New session screen (`NewSession.dc.html` @ `adafc19`): pill icons,
/// the agent's dot, the composer's radius, Attach and the Start icon.
pub const DRAFT_PILL_ICON: f32 = 14.;
pub const DRAFT_AGENT_DOT: f32 = 8.;
pub const DRAFT_COMPOSER_RADIUS: f32 = 10.;
pub const DRAFT_ATTACH_SIZE: f32 = 26.;
pub const DRAFT_ICON: f32 = 16.;
pub const DRAFT_SIDE_PADDING: f32 = 28.;

/// `token` in the theme in use.
pub fn color(token: u32) -> Rgba {
    rgb(shown(token))
}

/// `activityBar.background`, the icon bar of the right sidebar: `PANEL` in
/// the default theme, but not in every one, so it is not a token.
pub fn activity_bar() -> Rgba {
    rgb(crate::themes::current().activity_bar)
}

/// A size token as GPUI pixels.
pub fn size(token: f32) -> Pixels {
    px(token)
}

/// The size of interface text drawn at `token`: as far from the chosen size
/// (`appearance.interface_font_size`) as it is from `TEXT_BASE`.
pub fn text(token: f32) -> Pixels {
    px(token + metrics().interface)
}

/// [`text`] for what is in the code font (`appearance.code_font_size`).
pub fn code(token: f32) -> Pixels {
    px(token + metrics().code)
}

/// What code is drawn with, for ligatures on or off. For the places that
/// show code and not for the window: Inter uses the same feature.
pub fn ligatures() -> FontFeatures {
    if metrics().ligatures {
        FontFeatures::default()
    } else {
        FontFeatures::disable_ligatures()
    }
}

/// The fixed line height of interface text drawn at `token`.
pub fn line(height: f32, token: f32) -> Pixels {
    px((height * text(token).as_f32() / token).round())
}

/// [`line`] for what is in the code font.
pub fn code_line(height: f32, token: f32) -> Pixels {
    px((height * code(token).as_f32() / token).round())
}

/// The height of a box of one line of text drawn at `token`, the same in
/// both densities: it grows once the text has less than 8 to spare, or less
/// than it had when that was fewer. The larger font counts, as a line mixes
/// names and paths.
pub fn room(height: f32, token: f32) -> Pixels {
    let spare = (height - token).min(TEXT_ROOM);
    px(height.max(token + larger() + spare))
}

/// The height of a box of two lines, a name above its note: it grows with
/// both lines once the larger font is over the design's.
pub fn room_for_two(height: f32) -> Pixels {
    px(height + (2. * larger().max(0.) * LINE_OF_TEXT).ceil())
}

/// The width of a column of text that does not wrap, in proportion to the
/// larger font once it is over the design's.
pub fn column(width: f32) -> Pixels {
    px((width * (TEXT_BASE + larger().max(0.)) / TEXT_BASE).round())
}

/// The height of a line of text whose height is not set, in font sizes.
const LINE_OF_TEXT: f32 = std::f32::consts::GOLDEN_RATIO;

/// What a line of text has above and below it, together, at the least.
const TEXT_ROOM: f32 = 8.;

/// The larger font size, less `TEXT_BASE`.
fn larger() -> f32 {
    metrics().interface.max(metrics().code)
}

/// A height with one value for each density: comfortable, then compact.
#[derive(Debug, Clone, Copy)]
pub struct Dense(f32, f32);

/// The height of `token` in the density in use, or more when the text needs
/// it: 26 at 18, as in the design, and in proportion below.
pub fn height(token: Dense) -> Pixels {
    let chosen = if metrics().compact { token.1 } else { token.0 };
    px(chosen.max(((TEXT_BASE + larger()) * 26. / 18.).round()))
}

/// The widest the chat's messages and message box get.
pub fn chat_width() -> Length {
    match metrics().chat_width {
        Some(width) => px(width).into(),
        None => relative(1.).into(),
    }
}

/// [`chat_width`] for counting wrapped lines; the full width, which is not
/// known here, counts as the widest column.
pub fn chat_width_px() -> f32 {
    metrics().chat_width.unwrap_or(CHAT_MAX_WIDTH)
}

/// A size drawn for code at `TEXT_BASE`, for code at `font`
/// (`editor.font_size`): what opens over the text is as large as the text.
pub fn scaled(token: f32, font: f32) -> Pixels {
    px((token * font / TEXT_BASE).round())
}

/// Window banner under the title bar (`Notifications.dc.html`).
pub const BANNER_HEIGHT: f32 = 34.;
pub const BANNER_WARNING: u32 = WARNING_TINT;
pub const BANNER_INFO: u32 = PRIMARY_TINT;
/// The bar of a tab a command waits for (`058`).
pub const WAITING_BAR: u32 = 0x2c3440;
pub const WAITING_BAR_HEIGHT: f32 = 30.;
pub const WAITING_BAR_ICON: f32 = 14.;
pub const BANNER_ICON: f32 = 16.;
/// The outline of a panel banner.
pub const BANNER_WARNING_BORDER: u32 = 0x6b5f3c;
/// The badge of an info dialog (`Dialogs.dc.html`, "Claude Code was updated").
pub const BADGE_INFO: u32 = PRIMARY_TINT;

/// The composer starts at 2 rows and grows with its text up to the whole
/// rows that fit in this share of the chat's height, then scrolls inside.
/// Selected text: `PRIMARY` at this opacity (`057` FR-005).
pub const TEXT_SELECTION_OPACITY: f32 = 0.3;

/// A button of the toolbar over a chat selection (`057` FR-006).
pub const SELECTION_BUTTON_HEIGHT: f32 = 24.;
/// The session row's right-click menu (`037`).
pub const SESSION_MENU_WIDTH: f32 = 200.;
pub const TOOLBAR_BUTTON: f32 = 24.;
/// The space over the text of a code block, for its language and Copy.
pub const CODE_BLOCK_TOP: f32 = 30.;
pub const QUEUE_ROW_HEIGHT: Dense = Dense(26., 22.);
pub const COMPOSER_MIN_ROWS: usize = 2;
/// The side chat panel (`SideChat.dc.html` card 1): its width and the
/// range its left border drags in, and its header's height.
pub const SIDE_CHAT_WIDTH: f32 = 340.;
pub const SIDE_CHAT_MIN_WIDTH: f32 = 280.;
pub const SIDE_CHAT_MAX_WIDTH: f32 = 480.;
pub const SIDE_CHAT_HEADER_HEIGHT: Dense = Dense(36., 30.);
pub const COMPOSER_MAX_SHARE: f32 = 0.35;

/// Composer popups (`Main.dc.html` @ `c31c1b2`): the model and mode menus,
/// 10 above their button, their rows and the Effort control.
pub const MODEL_MENU_WIDTH: f32 = 390.;
/// The composer's "+" menu and the session's folders (`085`).
pub const PLUS_MENU_WIDTH: f32 = 330.;
pub const PLUS_ROW_HEIGHT: f32 = 30.;
pub const PLUS_NAME_WIDTH: f32 = 112.;
pub const FOLDERS_MENU_WIDTH: f32 = 390.;
pub const MODE_MENU_WIDTH: f32 = 440.;
/// The commands menu (no design screen yet): as wide as the mode menu,
/// scrolling past about eight rows.
pub const COMMANDS_MENU_WIDTH: f32 = 440.;
/// The running sub-agents' popover, at most (`037`).
pub const SUBAGENTS_MENU_MAX_HEIGHT: f32 = 420.;
pub const COMMANDS_MENU_MAX_HEIGHT: f32 = 340.;
pub const COMPOSER_MENU_GAP: f32 = 10.;
/// The composer's agent menu and its rows (`012`).
pub const AGENT_MENU_WIDTH: f32 = 260.;
pub const AGENT_MENU_ROW_HEIGHT: f32 = 32.;
pub const COMPOSER_MENU_ROW_HEIGHT: f32 = 30.;
pub const COMPOSER_MENU_FOOTER_HEIGHT: f32 = 28.;
pub const KEYCAP_HEIGHT: f32 = 18.;
pub const MODE_ICON_SIZE: f32 = 15.;
pub const MODE_LETTER_SIZE: f32 = 16.;
/// The mode letter's ring and letter (`Main.dc.html` @ `adafc19`).
pub const MODE_LETTER_BORDER: f32 = 1.5;
pub const MODE_LETTER_TEXT: f32 = 10.;
pub const EFFORT_TRACK_HEIGHT: f32 = 20.;
pub const EFFORT_STEP: f32 = 16.;
pub const EFFORT_DOT: f32 = 4.;
pub const EFFORT_DOT_CURRENT: f32 = 14.;

/// The chat timeline (`Main.dc.html` @ `33b7fe5`): the column left of an
/// entry, the line in it and where it ends, the dot's place and the ring
/// that cuts the line around it, the spinner, the group line and its rows,
/// the inset of a row's body, its code line height and the tints of added
/// and removed lines (the design's 10% success and danger on `SUNKEN`).
pub const TIMELINE_INSET: f32 = 22.;
pub const TIMELINE_LINE_X: f32 = 3.;
pub const TIMELINE_LINE_END: f32 = 10.;
pub const TIMELINE_DOT_TOP: f32 = 8.;
pub const TIMELINE_RING: f32 = 3.;
pub const TIMELINE_SPINNER: f32 = 11.;
pub const TIMELINE_SPINNER_OFFSET: f32 = 2.;
pub const TIMELINE_LINE_HEIGHT: f32 = 22.;
pub const TIMELINE_ROW_HEIGHT: Dense = Dense(26., 22.);
pub const TIMELINE_CHEVRON: f32 = 12.;
pub const TIMELINE_BODY_INSET: f32 = 20.;
/// The chip of a running app (`088`): the line around and in it, the widest
/// name of a command, the room the session's title keeps, and what the words
/// "Check in Browser" and "Stop" take.
pub const RUN_BORDER: u32 = 0x4d6b3c;
pub const RUN_NAME_WIDTH: f32 = 140.;
pub const RUN_TITLE_ROOM: f32 = 160.;
pub const RUN_WORDS: f32 = 180.;
/// The highest a picture of a tool is before "Show all" (`088`).
pub const PICTURE_HEIGHT: f32 = 320.;
pub const TIMELINE_CODE_LINE_HEIGHT: f32 = 19.;
pub const TIMELINE_ADDED: u32 = 0x292f2b;
pub const TIMELINE_REMOVED: u32 = 0x30272b;
/// The status line under the transcript while a turn runs (`ab12363`) and
/// the extra room after its spinner.
pub const STATUS_LINE_HEIGHT: f32 = 24.;
pub const STATUS_SPINNER_GAP: f32 = 3.;

/// Agents and their usage at the foot of the sessions sidebar
/// (`ec65498`): the heading, a row, its dot, meter and percentage, and the
/// usage popover with its buttons and bars.
pub const AGENTS_HEADING_HEIGHT: f32 = 22.;
pub const AGENTS_ROW_HEIGHT: Dense = Dense(26., 22.);
pub const AGENTS_DOT: f32 = 7.;
pub const AGENTS_METER_WIDTH: f32 = 44.;
pub const AGENTS_METER_HEIGHT: f32 = 4.;
pub const AGENTS_PERCENT_WIDTH: f32 = 30.;
pub const AGENTS_POPOVER_WIDTH: f32 = 380.;
pub const AGENTS_POPOVER_BAR_WIDTH: f32 = 352.;
pub const AGENTS_POPOVER_BUTTON: f32 = 24.;
pub const AGENTS_ICON: f32 = 13.;
pub const AGENTS_ICON_CLOSE: f32 = 14.;
/// The card of a code review (`087`, `CodeReview.dc.html`).
pub const REVIEW_CHECKBOX: f32 = 15.;
pub const REVIEW_TICK: f32 = 12.;
pub const REVIEW_CHEVRON: f32 = 13.;
pub const REVIEW_BUTTON_HEIGHT: f32 = 24.;
/// An open finding's text, from the row's edge.
pub const REVIEW_BODY_INSET: f32 = 37.;
pub const REVIEW_NONE_OPACITY: f32 = 0.45;
/// Under this width the buttons stand below each other.
pub const REVIEW_NARROW: f32 = 360.;
/// The most characters of a place before it loses its start.
pub const REVIEW_PLACE_CHARS: usize = 56;
/// The edge of a finding and of a comment in a diff, and where they start.
pub const REVIEW_EDGE: f32 = 2.;
pub const REVIEW_MARK_INSET: f32 = 50.;
/// "For: <finding>" under the header of a change.
pub const REVIEW_FOR_HEIGHT: Dense = Dense(26., 22.);

/// The plan's checkboxes.
pub const PLAN_CHECKBOX: f32 = 13.;
pub const PLAN_CHECKBOX_BORDER: f32 = 1.5;
pub const TEXT_PLAN_TICK: f32 = 10.;

/// Session history and usage (`Main.dc.html` @ `4ec2942`): the sessions
/// header's icon buttons, the history popover (2 above the header's
/// bottom), its tab bar, rows and age column, and the usage popover with
/// its button and context bar.
pub const SESSIONS_ICON_BUTTON: f32 = 24.;
/// The Sessions header's "N needs you" pill (`Main.dc.html` @ `dae88b2`).
pub const NEEDS_YOU_HEIGHT: f32 = 18.;
pub const HISTORY_WIDTH: f32 = 400.;
pub const HISTORY_TOP: f32 = 34.;
pub const HISTORY_TABS_HEIGHT: f32 = 38.;
pub const HISTORY_ROW_HEIGHT: f32 = 30.;
/// Not in the design: the tallest the history list grows before it scrolls.
pub const HISTORY_LIST_HEIGHT: f32 = 360.;
pub const USAGE_BUTTON_WIDTH: f32 = 26.;
pub const USAGE_BUTTON_HEIGHT: f32 = 22.;
pub const USAGE_TOP: f32 = 28.;
pub const RADIUS_ICON_BUTTON: f32 = 5.;
pub const RADIUS_POPOVER: f32 = 10.;

/// Dropdown menu (`Menus.dc.html`): 240 wide, 5 above and below the items.
pub const MENU_WIDTH: f32 = 240.;
/// The most an attached text takes over the message box (`074`).
pub const ATTACHED_TEXT_HEIGHT: f32 = 220.;
/// The blame commit card (`EditorDetails.dc.html` card 4).
pub const BLAME_CARD_WIDTH: f32 = 300.;
/// Quick fixes (`CodeEdits.dc.html` cards 1 and 2): the most the menu and
/// the card of a problem take, the server's text in that card, and the bulb.
pub const QUICK_FIX_MENU_MAX: f32 = 420.;
pub const QUICK_FIX_ROW_HEIGHT: f32 = 26.;
pub const QUICK_FIX_DOCS_HEIGHT: f32 = 240.;
/// The hover of a symbol, and the room above the line it needs.
pub const HOVER_WIDTH: f32 = 500.;
pub const HOVER_ROOM: f32 = 262.;
/// Rename Symbol: the field over the name, whose text covers the name's.
pub const RENAME_HEIGHT: f32 = 23.;
pub const RENAME_MIN_WIDTH: f32 = 170.;
pub const RENAME_PADDING: f32 = 6.;
pub const QUICK_FIX_BULB: f32 = 15.;
/// The indentation the bulb needs in the line of the cursor.
pub const QUICK_FIX_BULB_ROOM: f32 = 22.;
/// The completion list (card 7), and the docs beside it.
pub const COMPLETION_WIDTH: f32 = 420.;
pub const COMPLETION_ROW_HEIGHT: f32 = 24.;
pub const COMPLETION_ROWS: usize = 10;
pub const COMPLETION_KIND_WIDTH: f32 = 34.;
pub const COMPLETION_DOCS_WIDTH: f32 = 360.;
/// The parameter popover (card 8), and the room above the line it needs.
pub const HINTS_WIDTH: f32 = 520.;
pub const HINTS_DOCS_HEIGHT: f32 = 100.;
pub const HINTS_ROOM: f32 = 170.;
/// The tab context menu (`EditorDetails.dc.html` card 1).
pub const TAB_MENU_WIDTH: f32 = 280.;
pub const MENU_PADDING: f32 = 5.;
/// Not in the design: the height of a menu row.
pub const MENU_ITEM_HEIGHT: f32 = 28.;
/// A menu name in the title bar's menu bar (Linux, Windows; `043`).
pub const MENU_BAR_ITEM_HEIGHT: f32 = 24.;

/// The diff tab (`SourceControl.dc.html` @ `fc62caf`): its header, the
/// Split column headers, the line number column, the inset of hunk headers,
/// the mode chips; the branch picker's width (`specs/021-source-control-review`).
pub const DIFF_HEADER_HEIGHT: Dense = Dense(36., 30.);
pub const SPLIT_HEADER_HEIGHT: f32 = 28.;
pub const LINE_NUMBER_WIDTH: f32 = 34.;
pub const DIFF_HUNK_INSET: f32 = 52.;
pub const DIFF_CHIP_HEIGHT: f32 = 24.;
/// Not in the design: the narrowest a diff tab shows Split, as VS Code's
/// `diffEditor.renderSideBySideInlineBreakpoint`; how far past the view
/// its list lays out rows.
pub const DIFF_SPLIT_MIN_WIDTH: f32 = 900.;
pub const DIFF_LIST_OVERDRAW: f32 = 200.;
pub const PICKER_WIDTH: f32 = 520.;
/// Not in the design: the tallest the picker's list grows before it scrolls.
pub const PICKER_LIST_HEIGHT: f32 = 320.;

/// The Search view (`Main.dc.html` @ `fc62caf`): the search and replace
/// fields (`.si`), the include and exclude fields, the toggles in them
/// (`.sb`) and an active toggle's fill, the Toggle Replace and Toggle Search
/// Details buttons, the labels over the include and exclude fields, the
/// field column's left inset and the summary's.
pub const SEARCH_INPUT_HEIGHT: f32 = 26.;
pub const SEARCH_DETAIL_INPUT_HEIGHT: f32 = 24.;
pub const SEARCH_TOGGLE_SIZE: f32 = 20.;
pub const SEARCH_TOGGLE_ON: u32 = 0x2d3b4d;
pub const SEARCH_REPLACE_TOGGLE_WIDTH: f32 = 16.;
pub const SEARCH_DETAILS_HEIGHT: f32 = 16.;
pub const SEARCH_LABEL_HEIGHT: f32 = 13.;
pub const SEARCH_DETAILS_INSET: f32 = 20.;
pub const RADIUS_FIELD: f32 = 3.;

/// The References view (`References.dc.html` @ `fca210c`): where a line's text
/// starts, the lines above the list, and the name of an earlier search.
pub const REFERENCE_LINE_INSET: f32 = 40.;
pub const REFERENCES_LINE_HEIGHT: f32 = 18.;
pub const TEXT_REFERENCE_NAME: f32 = 12.5;

/// The 16 terminal colours, in ANSI order (black, red, green, yellow, blue,
/// magenta, cyan, white, then the bright ones). Values are the `terminal.ansi*`
/// keys of `themes/OneDark-Pro.json` in Binaryify/OneDark-Pro (master,
/// 2026-12-12); the design has no terminal palette of its own.
pub const TERMINAL_ANSI: [u32; 16] = [
    0x3f4451, 0xe05561, 0x8cc265, 0xd18f52, 0x4aa5f0, 0xc162de, 0x42b3c2, 0xd7dae0, 0x4f5666,
    0xff616e, 0xa5e075, 0xf0a45d, 0x4dc4ff, 0xde73ff, 0x4cd1e0, 0xe6e6e6,
];
/// `terminal.selectionBackground` (`#abb2bf` at 19% opacity), drawn over the
/// text's background.
pub const TERMINAL_SELECTION: u32 = 0xabb2bf;
pub const TERMINAL_SELECTION_ALPHA: f32 = 0.19;

fn terminal_rgb(c: u32) -> coris_terminal::Rgb {
    coris_terminal::Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// The colours a terminal resolves cell colours with.
pub fn terminal_palette() -> coris_terminal::Palette {
    coris_terminal::Palette {
        ansi: crate::themes::ansi().map(terminal_rgb),
        foreground: terminal_rgb(shown(FOREGROUND)),
        background: terminal_rgb(shown(BACKGROUND)),
        cursor: terminal_rgb(shown(FOREGROUND_BRIGHT)),
        selection: terminal_rgb(shown(TERMINAL_SELECTION)),
    }
}

/// Command center and quick pick (`008`, `de6c5d2`, `CommandPalette.dc.html`):
/// the buttons beside the box, and a 600-wide panel 4 from the top of the
/// window with a 28-high input and 24-high rows.
pub const NAV_BUTTON_SIZE: f32 = 26.;
pub const NAV_ICON_SIZE: f32 = 16.;
pub const SEARCH_ICON_SIZE: f32 = 13.;

/// Results in a tab (`SearchResults.dc.html`, `080`).
pub const RESULTS_FIELD_WIDTH: f32 = 150.;
pub const RESULTS_FILE_HEIGHT: f32 = 26.;
pub const RESULTS_NUMBER_GAP: f32 = 18.;
/// What Find found in the tab.
pub const RESULTS_FOUND: u32 = SEARCH_TOGGLE_ON;
/// A Back or Forward button with nowhere to go.
pub const NAV_DISABLED_OPACITY: f32 = 0.6;
pub const QUICK_PICK_WIDTH: f32 = 600.;
pub const QUICK_PICK_TOP: f32 = 4.;
pub const QUICK_PICK_INPUT_HEIGHT: f32 = 28.;
pub const QUICK_PICK_ROW_HEIGHT: f32 = 24.;
/// The icon slot at the start of a row.
pub const QUICK_PICK_ICON_SLOT: f32 = 16.;
pub const QUICK_PICK_LIST_MAX_HEIGHT: f32 = 640.;
/// Above and below the rule under the mode rows.
pub const QUICK_PICK_SEPARATOR_MARGIN: f32 = 3.;
pub const QUICK_PICK_FOOTER_BUTTON_HEIGHT: f32 = 22.;
/// The key caps of a key binding (`.kbd`): mono at 10.5, at least 14 wide.
pub const TEXT_KEY_CAP: f32 = 10.5;
pub const KEY_CAP_MIN_WIDTH: f32 = 14.;

// Keymap page (`SettingsKeymap.dc.html`, `017-settings-keymap`).

/// Between the scope line, heading, toolbar, table and footer.
pub const KEYMAP_GAP: f32 = 18.;
pub const KEYMAP_SEARCH_WIDTH: f32 = 300.;
pub const KEYMAP_SEARCH_ICON: f32 = 14.;
pub const KEYMAP_SEGMENT_HEIGHT: f32 = 24.;
pub const KEYMAP_HEADER_HEIGHT: f32 = 30.;
pub const KEYMAP_GROUP_HEIGHT: f32 = 26.;
/// Including the row's bottom line.
pub const KEYMAP_ROW_HEIGHT: f32 = 31.;
pub const KEYMAP_ACTION_WIDTH: f32 = 270.;
pub const KEYMAP_WHEN_WIDTH: f32 = 190.;
pub const KEYMAP_SOURCE_WIDTH: f32 = 70.;
pub const KEYMAP_LAST_WIDTH: f32 = 52.;
pub const KEYMAP_KEY_SIZE: f32 = 20.;
pub const KEYMAP_RECORDING_HEIGHT: f32 = 24.;
pub const KEYMAP_DOT: f32 = 7.;

// General page (`SettingsGeneral.dc.html`, `014-settings-general`).

pub const GENERAL_COLUMN_GAP: f32 = 24.;
pub const GENERAL_SECTION_GAP: f32 = 16.;
/// Between the scope row, the heading and the columns.
pub const GENERAL_GAP: f32 = 18.;
pub const GENERAL_ROW_HEIGHT: f32 = 44.;
pub const GENERAL_ROW_PADDING_LEFT: f32 = 14.;
pub const GENERAL_ROW_PADDING_RIGHT: f32 = 12.;
pub const GENERAL_ROW_GAP: f32 = 10.;
/// Below a section caption.
pub const GENERAL_CAPTION_GAP: f32 = 8.;
pub const GENERAL_LOCK: f32 = 12.;
pub const GENERAL_DOT: f32 = 6.;
/// From the row's left edge to the dot.
pub const GENERAL_DOT_LEFT: f32 = 5.;
pub const GENERAL_FROM_SIZE: f32 = 11.5;
pub const GENERAL_SEGMENT_HEIGHT: f32 = 24.;
pub const GENERAL_SWITCH_WIDTH: f32 = 34.;
pub const GENERAL_SWITCH_HEIGHT: f32 = 20.;
pub const GENERAL_SWITCH_KNOB: f32 = 16.;
/// The size between − and + (`SettingsAppearance.dc.html`).
pub const GENERAL_FONT_SIZE_WIDTH: f32 = 34.;
pub const GENERAL_FIELD_WIDTH: f32 = 190.;
pub const GENERAL_AGENT_MENU_WIDTH: f32 = 220.;
/// The menu of a notification row (`014` US5).
pub const GENERAL_NOTIFY_MENU_WIDTH: f32 = 260.;
/// A section a wider scope may not change.
pub const GENERAL_LOCKED_OPACITY: f32 = 0.45;

// Appearance page (`SettingsAppearance.dc.html`, `016-settings-appearance`).

/// A card of a One Dark Pro theme: its least width, its swatch, the strips
/// of the activity bar and the sidebar in it, and a line of "text".
pub const APPEARANCE_CARD_MIN: f32 = 96.;
pub const APPEARANCE_SWATCH_HEIGHT: f32 = 48.;
pub const APPEARANCE_SWATCH_ACTIVITY: f32 = 8.;
pub const APPEARANCE_SWATCH_PANEL: f32 = 0.28;
pub const APPEARANCE_SWATCH_LINE: f32 = 4.;
pub const APPEARANCE_CHECK: f32 = 16.;
/// The chip of a palette, its swatch and the check on it.
pub const APPEARANCE_CHIP_HEIGHT: f32 = 22.;
pub const APPEARANCE_CHIP_SWATCH_WIDTH: f32 = 24.;
pub const APPEARANCE_CHIP_SWATCH_HEIGHT: f32 = 16.;
pub const APPEARANCE_CHIP_CHECK: f32 = 14.;
pub const APPEARANCE_PREVIEW_WIDTH: f32 = 380.;
/// The longest name of a font on its chip.
pub const APPEARANCE_FONT_NAME: f32 = 160.;

// Select menu (`Menus.dc.html`).

pub const SELECT_WIDTH: f32 = 240.;
pub const SELECT_TICK: f32 = 14.;
/// Above the search field of the font list.
pub const SELECT_FIELD_TOP: f32 = 3.;
/// Rows of the font list before it scrolls.
pub const SELECT_ROWS: usize = 7;

// Git page (`SettingsGit.dc.html`, `026-settings-git`).

/// The right column (Remotes, Issue linking, Pull requests) to the left one.
pub const GIT_RIGHT_COLUMN_FLEX: f32 = 1.35;
pub const GIT_REMOTE_HEADER_HEIGHT: f32 = 28.;
pub const GIT_REMOTE_ROW_HEIGHT: f32 = 52.;
pub const GIT_REMOTE_FOOTER_HEIGHT: f32 = 40.;
pub const GIT_REMOTE_NAME_WIDTH: f32 = 70.;
/// The "fetch" and "push" labels before a URL.
pub const GIT_REMOTE_URL_LABEL: f32 = 46.;
pub const GIT_URL_LINE_HEIGHT: f32 = 19.;
pub const GIT_ACTION_WIDTH: f32 = 24.;
pub const GIT_ACTION_ICON: f32 = 14.;
pub const GIT_BRANCHES_MENU_WIDTH: f32 = 200.;

// Permissions page (`SettingsPermissions.dc.html`, `015-settings-permissions`).

pub const PERM_RIGHT_COLUMN_WIDTH: f32 = 340.;
pub const PERM_ACTION_ROW_HEIGHT: f32 = 42.;
pub const PERM_TRUST_ROW_HEIGHT: f32 = 38.;
pub const PERM_RULE_ROW_HEIGHT: f32 = 34.;
pub const PERM_ADD_ROW_HEIGHT: f32 = 36.;
pub const PERM_RULE_KIND_WIDTH: f32 = 42.;
pub const PERM_TRUST_NAME_WIDTH: f32 = 60.;
pub const PERM_TRUST_STATE_WIDTH: f32 = 62.;
pub const PERM_PATTERN_HEIGHT: f32 = 24.;
pub const PERM_PATTERN_RADIUS: f32 = 5.;
pub const PERM_REMOVE_SIZE: f32 = 15.;
pub const PERM_REMOVE_WIDTH: f32 = 18.;

// Merge editor (`032`, `MergeEditor.dc.html`).
/// The path bar under the tab row.
pub const MERGE_PATH_HEIGHT: f32 = 24.;
/// The Incoming, Current and Result headers.
pub const MERGE_PANE_HEADER_HEIGHT: f32 = 28.;
/// The action and label rows of a conflict.
pub const TEXT_MERGE_ACTION: f32 = 11.5;
pub const TEXT_MERGE_CODE: f32 = 12.5;
/// A conflict box starts this far right of the line numbers.
pub const MERGE_BOX_INSET: f32 = 0.;
/// And ends this far from the pane's right edge.
pub const MERGE_BOX_RIGHT: f32 = 12.;
// The colours are VS Code's dark `mergeEditor.*` defaults.
/// Changed lines in Incoming and Current, and accepted ones in the Result.
pub const MERGE_CHANGE: u32 = 0x9bb955;
pub const MERGE_CHANGE_ALPHA: f32 = 0.2;
/// An unhandled conflict's lines in the Result.
pub const MERGE_CONFLICTING_LINES: u32 = 0xffea00;
pub const MERGE_CONFLICTING_LINES_ALPHA: f32 = 0.28;
/// An unhandled conflict's border; away from focus at half strength.
pub const MERGE_UNHANDLED_BORDER: u32 = 0xffa600;
pub const MERGE_UNHANDLED_BORDER_ALPHA: f32 = 0.5;
/// A handled conflict's border, focused and not.
pub const MERGE_HANDLED_FOCUSED_BORDER: u32 = 0xc1c1c1;
pub const MERGE_HANDLED_FOCUSED_BORDER_ALPHA: f32 = 0.8;
pub const MERGE_HANDLED_BORDER: u32 = 0x868686;
pub const MERGE_HANDLED_BORDER_ALPHA: f32 = 0.29;
/// A pane line, and the scroll step of Previous/Next conflict.
pub const MERGE_LINE_HEIGHT: f32 = 20.;
/// The tab row's toolbar buttons and separators (`MergeEditor.dc.html` `.tb`).
pub const MERGE_TOOL_SIZE: f32 = 26.;
pub const MERGE_TOOL_SEPARATOR: f32 = 16.;

// Welcome screen (`009`, `Welcome.dc.html`).
/// The column, centered, padded 40 × 24 with 28 between blocks.
pub const WELCOME_MAX_WIDTH: f32 = 720.;
pub const WELCOME_PAD_Y: f32 = 40.;
pub const WELCOME_PAD_X: f32 = 24.;
pub const WELCOME_GAP: f32 = 28.;
/// The lockup: the mark and "coris" in the code font.
pub const WELCOME_MARK_SIZE: f32 = 52.;
pub const TEXT_WELCOME_LOCKUP: f32 = 34.;
/// "Open a workspace" and the line under it.
pub const TEXT_WELCOME_TITLE: f32 = 26.;
pub const WELCOME_TITLE_LINE: f32 = 32.;
pub const WELCOME_TITLE_GAP: f32 = 8.;
pub const WELCOME_LINE_HEIGHT: f32 = 22.;
/// Open folder, Open workspace file, Clone repository.
pub const WELCOME_BUTTON_HEIGHT: f32 = 36.;
/// The RECENT and AGENTS ON THIS COMPUTER labels, 8 above their card.
pub const WELCOME_LABEL_HEIGHT: f32 = 14.;
pub const WELCOME_LABEL_GAP: f32 = 8.;
pub const WELCOME_RECENT_ROW: f32 = 52.;
pub const WELCOME_AGENT_ROW: f32 = 40.;
pub const WELCOME_AGENT_NAME_WIDTH: f32 = 110.;
/// The note under the agents card: 8 above, one 12 px line of 16.
pub const WELCOME_NOTE_GAP: f32 = 8.;
pub const WELCOME_NOTE_LINE: f32 = 16.;
/// The link color on hover (`a:hover`).
pub const LINK_HOVER: u32 = 0x8cc7f5;

// The Context popover (`ContextUsage.dc.html` @ `adafc19`, `048`).
pub const CONTEXT_POPOVER_WIDTH: f32 = 380.;
pub const CONTEXT_TITLE: f32 = 15.;
pub const CONTEXT_BAR_HEIGHT: f32 = 6.;
pub const CONTEXT_SWATCH: f32 = 11.;
pub const CONTEXT_ROW_HEIGHT: f32 = 26.;
pub const CONTEXT_ITEM_HEIGHT: f32 = 24.;
pub const CONTEXT_TOKENS_WIDTH: f32 = 64.;
pub const CONTEXT_SHARE_WIDTH: f32 = 52.;
/// A group's list scrolls past this height (eight items and a bit).
pub const CONTEXT_LIST_MAX: f32 = 156.;
/// Category colours (`ContextUsage.dc.html` @ `adafc19`).
pub const CONTEXT_MESSAGES: u32 = PRIMARY;
pub const CONTEXT_TOOLS: u32 = SUCCESS;
pub const CONTEXT_MCP: u32 = WARNING;
pub const CONTEXT_OTHER: u32 = COMMENT;
pub const CONTEXT_BUFFER: u32 = 0x4b5263;
/// The ring's button, the ring across, and its stroke.
pub const CONTEXT_RING_BUTTON: f32 = 28.;
pub const CONTEXT_RING: f32 = 18.;
pub const CONTEXT_RING_STROKE: f32 = 2.4;

// Background tasks (`BackgroundTasks.dc.html` @ `b882446`, `073`).
pub const TASK_ICON: f32 = 15.;
/// The terminal icon of a session's row.
pub const TASK_ROW_ICON: f32 = 13.;
/// The command in the tab of its output; a longer one is cut.
pub const OUTPUT_TAB_MAX_WIDTH: f32 = 220.;
pub const OUTPUT_STOP_HEIGHT: f32 = 28.;

/// The Remote Control tag of the composer (`040`).
pub const REMOTE_CONTROL_HEIGHT: f32 = 20.;

// Sub-agents (`Subagents.dc.html`, `Main.dc.html` @ `adafc19`, `049`).
pub const SUBAGENT: u32 = PURPLE;
pub const SUBAGENT_BLOCK: u32 = 0x252a33;
pub const SUBAGENT_CHIP_BORDER: u32 = 0x5a3f66;
/// A block or a request waiting for the user.
pub const SUBAGENT_WAITING_BORDER: u32 = 0x7d6347;
/// The request's background: the agent orange at 8%.
pub const SUBAGENT_REQUEST_BG: u32 = 0xd19a6614;
pub const SUBAGENT_EDGE: f32 = 2.;
pub const SUBAGENT_BOT: f32 = 14.;
pub const SUBAGENT_STATE_ICON: f32 = 13.;
pub const SUBAGENT_STATE_DOT: f32 = 7.;
pub const SUBAGENT_CHIP_HEIGHT: f32 = 18.;
pub const SUBAGENT_BUTTON: f32 = 24.;
pub const SUBAGENT_STOP_ICON: f32 = 12.;
pub const SUBAGENT_STEP_HEIGHT: f32 = 22.;
pub const SUBAGENT_STEP_ICON: f32 = 12.;
/// The steps' left inset, under the task.
pub const SUBAGENT_STEPS_INSET: f32 = 50.;
/// Running blocks show this many of their latest steps.
pub const SUBAGENT_STEPS_SHOWN: usize = 4;
pub const SUBAGENT_COUNTS_TEXT: f32 = 11.5;
pub const SUBAGENT_RETURNED_INSET: f32 = 26.;
pub const SUBAGENT_RETURNED_TEXT: f32 = 12.5;
/// Characters read for the folded lines: more than three lines hold.
pub const SUBAGENT_RETURNED_CHARS: usize = 1200;
pub const SUBAGENT_REQUEST_RADIUS: f32 = 7.;
pub const SUBAGENT_PANE_HEADER: f32 = 34.;
/// The composer chip's two dots.
pub const SUBAGENT_CHIP_DOT_SMALL: f32 = 3.;
pub const SUBAGENT_CHIP_DOT: f32 = 6.;
pub const AGENT_MAP_WIDTH: f32 = 480.;
pub const AGENT_MAP_RADIUS: f32 = 10.;
/// A sub-agent's row under the main agent's, and its tree line.
pub const AGENT_MAP_INDENT: f32 = 34.;
pub const AGENT_MAP_TREE_X: f32 = 17.;
/// The sessions list: a sub-agent's row under the selected session.
pub const SESSIONS_SUBAGENT_ROW: f32 = 22.;
pub const SESSIONS_SUBAGENT_INDENT: f32 = 26.;
pub const SESSIONS_BOT: f32 = 11.;
pub const AGENT_MAP_TITLE: f32 = 14.;
/// Settings › MCP servers (`SettingsMcp.dc.html` @ `78be485`).
pub const MCP_ROW_HEIGHT: f32 = 54.;
pub const MCP_ADD_ROW_HEIGHT: f32 = 40.;
pub const MCP_DOT: f32 = 8.;
pub const MCP_STATUS_WIDTH: f32 = 140.;
pub const MCP_ACTION_HEIGHT: f32 = 22.;
pub const MCP_BUTTON_HEIGHT: f32 = 26.;
pub const MCP_DETAIL_WIDTH: f32 = 360.;
pub const MCP_TOOL_ROW_HEIGHT: f32 = 30.;
pub const MCP_TOOL_NAME_WIDTH: f32 = 150.;
pub const MCP_TICK: f32 = 14.;
pub const MCP_TICK_OFF: u32 = 0x4b5263;
pub const MCP_LOG_HEIGHT: f32 = 200.;
pub const MCP_ERROR_BACKGROUND: u32 = 0x3a2328;
pub const TEXT_MCP_ADD: f32 = 12.5;
pub const TEXT_MCP_MONO: f32 = 11.5;
pub const TEXT_MCP_NAME: f32 = 15.;
pub const MCP_ADD_CHOICE_HEIGHT: f32 = 34.;
/// The `/mcp` popover (`052`, `McpComposer.dc.html` @ `7c0beff`).
pub const MCP_POPOVER_WIDTH: f32 = 520.;
pub const MCP_POPOVER_LIST_HEIGHT: f32 = 330.;
/// A server still connecting, and Add server's form (`McpComposer.dc.html`
/// @ `7c0beff`).
pub const MCP_CONNECTING: u32 = 0xd19a66;
pub const MCP_ADD_LABEL_WIDTH: f32 = 64.;
pub const MCP_ADD_FIELD_HEIGHT: f32 = 28.;
pub const MCP_ADD_SWITCH_HEIGHT: f32 = 26.;
/// The peek panel (`078`, `PeekCalls.dc.html` @ `fca210c`): its title row, the
/// list beside the code, and below it in a view narrower than the third.
pub const PEEK_TITLE_HEIGHT: f32 = 28.;
pub const PEEK_LIST_WIDTH: f32 = 210.;
pub const PEEK_LIST_BESIDE: f32 = 480.;
pub const PEEK_LIST_BELOW: f32 = 96.;
/// The lines of a file in the list.
pub const PEEK_LINE_INSET: f32 = 27.;

#[cfg(test)]
mod tests {
    use coris_settings::{AppearanceSettings, AppearanceSize, ChatWidth, Density};

    use super::*;
    use crate::themes::{Metrics, set_metrics};

    fn draw_with(change: impl FnOnce(&mut AppearanceSettings)) {
        let mut appearance = AppearanceSettings::default();
        change(&mut appearance);
        set_metrics(Metrics::of(&appearance));
    }

    #[test]
    fn the_defaults_are_the_design() {
        draw_with(|_| {});
        for token in [TEXT_BADGE, TEXT_SM, TEXT_TAB, TEXT_BASE, TEXT_TITLE] {
            assert_eq!((text(token), code(token)), (px(token), px(token)));
            assert_eq!(line(22., token), px(22.));
            assert_eq!(code_line(21., token), px(21.));
        }
        // Boxes with more room than 8, and with less.
        for (box_height, token) in [
            (22., TEXT_BASE),
            (CHIP_HEIGHT, TEXT_XS),
            (KEYCAP_HEIGHT, 11.),
        ] {
            assert_eq!(room(box_height, token), px(box_height));
        }
        assert_eq!(room_for_two(GENERAL_ROW_HEIGHT), px(GENERAL_ROW_HEIGHT));
        assert_eq!(column(GRAPH_COMMIT_WIDTH), px(GRAPH_COMMIT_WIDTH));
        for token in [TAB_BAR_HEIGHT, ROW_HEIGHT, GRAPH_ROW_HEIGHT] {
            assert_eq!(height(token), px(token.0));
        }
        assert_eq!(chat_width(), px(CHAT_MAX_WIDTH).into());
        assert_eq!(ligatures(), FontFeatures::default());
    }

    #[test]
    fn a_text_keeps_its_distance_from_the_chosen_size() {
        draw_with(|a| a.interface_font_size = AppearanceSize::new(14));
        assert_eq!((text(TEXT_SM), code(TEXT_SM)), (px(13.), px(12.)));
        draw_with(|a| a.code_font_size = AppearanceSize::new(11));
        assert_eq!((text(TEXT_SM), code(TEXT_SM)), (px(12.), px(10.)));
        assert_eq!(code_line(LINE_HEIGHT_CODE, TEXT_BASE), px(18.));
        assert_eq!(room(22., TEXT_BASE), px(22.), "nothing gets lower");
        draw_with(|a| {
            a.interface_font_size = AppearanceSize::new(11);
            a.code_font_size = AppearanceSize::new(11);
        });
        assert_eq!(room_for_two(44.), px(44.));
        assert_eq!(column(64.), px(64.));
    }

    #[test]
    fn heights_follow_the_density_and_make_room_for_the_larger_font() {
        draw_with(|a| a.density = Density::Compact);
        assert_eq!(height(ROW_HEIGHT), px(22.));
        for (size, row) in [(15, 22.), (16, 23.), (17, 25.)] {
            draw_with(|a| {
                a.density = Density::Compact;
                a.code_font_size = AppearanceSize::new(size);
            });
            assert_eq!(height(ROW_HEIGHT), px(row), "{size}");
        }
        for of_code in [false, true] {
            draw_with(|a| {
                a.density = Density::Compact;
                let size = AppearanceSize::new(18);
                match of_code {
                    true => a.code_font_size = size,
                    false => a.interface_font_size = size,
                }
            });
            assert_eq!(height(ROW_HEIGHT), px(26.));
            assert_eq!(height(TAB_BAR_HEIGHT), px(30.));
            assert_eq!(room(TREE_ROW_HEIGHT, TEXT_BASE), px(26.));
            // Lines of 29.1 and 25.9 in it, and a commit of 7 at 0.6 of 17.
            assert_eq!(room_for_two(44.), px(61.));
            assert_eq!(column(GRAPH_COMMIT_WIDTH), px(89.));
        }
    }

    #[test]
    fn the_chat_can_take_the_full_width() {
        draw_with(|a| a.chat_width = ChatWidth::Narrow);
        assert_eq!(chat_width(), px(640.).into());
        draw_with(|a| a.chat_width = ChatWidth::Full);
        assert_eq!(chat_width(), relative(1.).into());
    }
}
