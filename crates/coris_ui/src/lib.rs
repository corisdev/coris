//! The GPUI layer: application shell and panels.
//!
//! This is the only library crate that depends on GPUI. Panels are thin views
//! over the core crates (`coris_workspace`, `coris_project`, `coris_git`, ...),
//! which hold the logic and are tested without a window.
//!
//! The shell follows the `Main` screen of the design repository: a title bar,
//! sessions on the left, the agent in the center, review tools on the right
//! and a status bar. Until the features behind them exist, the regions show
//! the placeholder data in [`sample`]; only tab selection works.

mod adapter_updates;
mod after_turn;
mod agent_sessions;
mod agent_usage;
mod appearance_view;
mod assets;
mod background_tasks;
mod banner;
mod blame_view;
mod branch_picker;
mod browser_check;
#[cfg(test)]
mod browser_check_tests;
mod changing;
mod chat;
mod code_actions;
mod command_link;
mod commanding;
mod compare_file;
mod compare_view;
mod completion_menu;
mod composer;
mod context_panel;
mod diagram_tab;
mod diagrams;
mod dialog;
mod diff_comments;
mod diff_toolbar;
mod diff_view;
mod edit_commands;
mod editing;
mod editor;
mod editor_menu;
mod files;
mod find_bar;
mod folder_contents;
mod folder_dialog;
mod follow_view;
mod formatting;
mod general_view;
mod git_panel;
mod git_settings_view;
mod github;
mod graph_view;
mod groups_view;
mod history;
mod icons;
mod image_view;
mod keymap_view;
mod line_changes;
mod lsp;
mod lsp_offer;
mod lsp_panel;
mod lsp_settings_view;
mod mcp_popover;
mod mcp_view;
mod mention_menu;
mod menu_bar;
mod menus;
mod merge_view;
mod new_session;
mod palette;
mod panels;
mod parameter_hints;
mod peek;
mod permissions_view;
mod plan_card;
mod plan_tab;
#[cfg(test)]
mod plan_tests;
mod problems;
mod project_formatter;
mod pull_request;
mod question_card;
mod rebase_view;
mod references;
mod rename_symbol;
mod replacing;
mod results_tab;
mod review_card;
#[cfg(test)]
mod review_card_tests;
mod review_diff;
mod right_sidebar;
mod sample;
#[cfg(test)]
mod sample_repo;
mod scrollbars;
mod search;
mod searching;
mod select_menu;
mod send_to_session;
mod sending_results;
mod session_menu;
mod session_messages;
mod sessions;
mod settings_view;
mod sidebar;
mod split;
mod split_view;
mod startup;
mod status_bar;
mod subagents;
mod synced_panes;
mod syntax;
mod syntax_tokens;
mod tab_menu;
mod task_launch;
mod task_output;
mod task_problems;
mod task_prompt;
mod tasking;
mod tasks_panel;
mod terminal_commands;
mod terminal_find;
mod terminal_view;
mod terminals;
mod test_marks;
mod testing;
mod tests_line;
mod tests_panel;
mod theme;
mod theme_picker;
mod themes;
mod timeline_panel;
mod timelining;
mod title_bar;
mod title_menu;
mod toast;
#[cfg(test)]
mod tool_picture_tests;
mod tool_pictures;
mod update_model;
#[cfg(all(feature = "visual-test", target_os = "macos"))]
pub mod visual;
mod welcome;
mod widgets;
mod windows;
mod workspace_actions;
mod workspace_menu;
mod worktree_run;

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use coris_project::{FsEvent, Watcher};
use coris_settings::SettingsStore;
use coris_workspace::command::Start;
use coris_workspace::{StateStore, WindowMode, WindowPlacement, Workspace};
use futures::StreamExt as _;

use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, DisplayId, Entity,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, ScrollHandle, Styled as _,
    Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, div, point,
};

use crate::diff_view::{DiffId, Diffs};
use crate::editor::{DocId, Editors, EditorsEvent, FileView, TabInfo};
use crate::files::{FilesEvent, FilesPanel, SharedWatcher};
use crate::git_panel::{AskTrust, GitPanel};
use crate::search::{SearchEvent, SearchPanel};
use crate::startup::Boot;
use crate::theme::{color, size};
use crate::widgets::Fonts;

pub const APP_NAME: &str = "Coris";
/// The app's identifier: the macOS bundle's, and on Linux the name of the
/// desktop entry (`assets/linux/dev.shoal.Coris.desktop`).
const APP_ID: &str = "dev.shoal.Coris";

/// Tabs of the center column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterTab {
    Chat,
    Terminal,
    /// The commit graph (`005-git-graph`).
    Graph,
    /// A file open in the editor.
    File(DocId),
    /// A diff of a file or a group of changes (`021-source-control-review`).
    Diff(DiffId),
    /// The Interactive Rebase screen (`025-interactive-rebase`).
    Rebase,
    /// A merge editor tab (`032-merge-editor`).
    Merge(merge_view::MergeId),
    /// The Settings screen (`007-settings`).
    Settings,
    /// Compare attempts of a task (`066`): one at a time.
    Compare,
    /// An agent's plan (`069`).
    Plan(plan_tab::PlanTabId),
    /// A diagram alone (`079` US3).
    Diagram(diagram_tab::DiagramTabId),
    /// Results kept in a tab (`080` US3).
    Results(results_tab::ResultsTabId),
    /// The output of a background task (`073` US4).
    TaskOutput(task_output::OutputId),
    /// What a folder brings for agents (`091` US3).
    Contents(folder_contents::page::ContentsTabId),
}

/// Tabs of the right sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightTab {
    Files,
    Changes,
    Search,
    References,
    Tasks,
    Tests,
    Timeline,
}

gpui_kit::actions!(shell, [ToggleSessionsSidebar, ToggleRightSidebar]);

/// ⌘B / Ctrl B and ⌘⌥B / Ctrl Alt B hide and show the sidebars (`017`).
pub(crate) const SESSIONS_SIDEBAR_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-b"
} else {
    "ctrl-b"
};
pub(crate) const RIGHT_SIDEBAR_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-alt-b"
} else {
    "ctrl-alt-b"
};

/// With no key context, so both work wherever focus is; a focused terminal
/// keeps them on Linux (`terminals::KEYS_FOR_PROGRAMS`).
pub(crate) fn init_shell_keys(cx: &mut App) {
    cx.bind_keys([
        gpui_kit::KeyBinding::new(SESSIONS_SIDEBAR_KEY, ToggleSessionsSidebar, None),
        gpui_kit::KeyBinding::new(RIGHT_SIDEBAR_KEY, ToggleRightSidebar, None),
    ]);
}

/// What the application starts with.
pub struct Launch {
    /// A folder or a workspace file to open.
    pub path: Option<PathBuf>,
    /// After an update the last session's windows come back (`045` FR-007).
    pub start: Start,
    /// What the `coris` command reaches this process through (`058`).
    #[cfg(unix)]
    pub owner: Option<coris_workspace::command::channel::Owner>,
}

/// Starts the application and blocks until it quits.
pub fn run(launch: Launch) {
    let after_update = launch.start == Start::AfterUpdate;
    let app = gpui_kit::application().with_assets(assets::Assets);
    app.on_reopen(windows::reopen);
    app.run(move |cx| {
        gpui_kit::init(cx);
        Fonts::install(cx);
        apply_theme(&Default::default(), cx);
        git_panel::init(cx);
        terminals::init(cx);
        graph_view::init(cx);
        editing::init(cx);
        agent_sessions::init(cx);
        composer::init(cx);
        review_card::init(cx);
        searching::init(cx);
        terminal_find::init(cx);
        split::init(cx);
        settings_view::init(cx);
        palette::init(cx);
        theme_picker::init(cx);
        init_shell_keys(cx);
        menus::init(cx);
        commanding::init(cx);
        edit_commands::init(cx);
        keymap_view::init(cx);
        merge_view::init(cx);
        scrollbars::init(cx);
        cx.set_global(windows::AppState::open());
        // The automatic checks run only for a release build (`045` US3).
        let exe = std::env::current_exe().unwrap_or_default();
        let automatic = !coris_workspace::updates::is_source_build(&exe, cfg!(debug_assertions));
        update_model::UpdateModel::install(
            cx.global::<windows::AppState>().state.clone(),
            coris_workspace::updates::UpdateDir::new(&coris_workspace::user_data_dir()),
            automatic,
            cx,
        );
        adapter_updates::AdapterUpdates::install_global(
            cx.global::<windows::AppState>().state.clone(),
            cx.global::<windows::AppState>().agents_dir.clone(),
            automatic,
            cx,
        );
        let state = &cx.global::<windows::AppState>().state;
        let hint = state.is_hint_closed(github::bars::HINT).unwrap_or(false);
        github::start(coris_workspace::user_data_dir(), hint, cx);
        let opening = if launch.start == Start::ForCommand {
            commanding::wait_for_the_first(cx);
            Vec::new()
        } else {
            open_start_windows(launch.path, after_update, cx)
        };
        cx.spawn(async move |cx| {
            for window in opening {
                let _ = window.await;
            }
            cx.update(command_link::start);
            // Commands choose among the windows, so these come first.
            #[cfg(unix)]
            if let Some(owner) = launch.owner {
                let requests = cx.update(commanding::sender);
                owner.serve(Default::default(), move |incoming| {
                    let _ = requests.unbounded_send(incoming.into());
                });
            }
        })
        .detach();
        // An update in place leaves the entry of the old app id (`056`).
        if cfg!(target_os = "linux")
            && let Some(home) = std::env::home_dir()
        {
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = coris_workspace::updates::rename_launcher(&home) {
                        eprintln!("coris: the launcher entry could not be renamed: {error}");
                    }
                })
                .detach();
        }
        // An update kept from the last run is verified again (`045`).
        cx.defer(move |cx| {
            let settings = update_model::user_update_settings(cx).unwrap_or_default();
            if let Some(updates) = update_model::UpdateModel::global(cx) {
                updates.update(cx, |m, cx| {
                    // A start by the helper leaves its files: it is at work.
                    if !after_update {
                        coris_workspace::updates::clean_leftovers(&m.dir, m.kind.target());
                    }
                    m.read_result(cx);
                    m.restore_kept(&settings, cx);
                });
            }
        });
    });
}

/// The windows of an ordinary start (`Boot::open_all`).
fn open_start_windows(
    path: Option<PathBuf>,
    after_update: bool,
    cx: &mut App,
) -> Vec<OpeningWindow> {
    let boots = Boot::open_all(path, after_update, cx.global::<windows::AppState>());
    let focused = boots.iter().position(|(_, focused)| *focused);
    let opening = boots
        .into_iter()
        .map(|(boot, _)| open_main_window(boot, cx))
        .collect();
    // The window focused at quit comes to the front (`036` FR-008).
    if let Some(index) = focused {
        cx.defer(move |cx| windows::Windows::activate_nth(index, cx));
    }
    opening
}

/// Points the component library's theme at the design tokens, so the parts
/// it draws (the composer's input) match the rest of the window.
/// Where the toasts are drawn: above the component library's dialog layers,
/// which start at 10 and take one more for each open dialog.
const TOAST_PRIORITY: usize = 100;

/// The appearance the windows are drawn with (`016`).
struct Appearance;

impl gpui_kit::Global for Appearance {}

/// Draws every window with `appearance` from now on; each [`Shell`] follows
/// in [`Shell::recolor`].
fn apply_theme(appearance: &coris_settings::AppearanceSettings, cx: &mut App) {
    syntax::register_languages();
    themes::set(appearance.theme);
    themes::set_metrics(themes::Metrics::of(appearance));
    Theme::change(ThemeMode::Dark, None, cx);
    widgets::use_motion(appearance.reduce_motion, cx);
    let fonts = Fonts::of(appearance, cx);
    cx.set_global(fonts.clone());
    Theme::update(cx, |t| {
        t.font_family = fonts.ui;
        t.mono_font_family = fonts.mono;
        t.font_size = theme::text(theme::TEXT_BASE);
        t.mono_font_size = theme::code(theme::TEXT_BASE);
        t.background = color(theme::BACKGROUND).into();
        t.foreground = color(theme::FOREGROUND_BRIGHT).into();
        t.muted_foreground = color(theme::SUBTLE).into();
        t.border = color(theme::BORDER_STRONG).into();
        // The component's menus and the editor's popups.
        t.popover = color(theme::ELEVATED).into();
        t.popover_foreground = color(theme::FOREGROUND).into();
        t.accent = color(theme::SELECTED).into();
        t.accent_foreground = color(theme::FOREGROUND_BRIGHT).into();
        t.caret = color(theme::PRIMARY).into();
        // Selected text stands out on the background and on a message's
        // `SELECTED` bubble (`057` FR-005).
        t.selection = color(theme::PRIMARY)
            .opacity(theme::TEXT_SELECTION_OPACITY)
            .into();
        t.title_bar = color(theme::PANEL).into();
        t.title_bar_border = color(theme::BORDER).into();
        t.overlay = gpui_kit::hsla(0., 0., 0., theme::OVERLAY_OPACITY);
        t.highlight_theme = syntax::highlight_theme(appearance);
    });
    cx.set_global(Appearance);
    cx.refresh_windows();
}

/// Where `window` is and how it is shown, to open it there again (`044`).
fn placement_of(window: &Window, cx: &App) -> WindowPlacement {
    let (mode, bounds) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (WindowMode::Windowed, bounds),
        WindowBounds::Maximized(bounds) => (WindowMode::Maximized, bounds),
        WindowBounds::Fullscreen(bounds) => (WindowMode::Fullscreen, bounds),
    };
    WindowPlacement {
        x: bounds.origin.x.as_f32(),
        y: bounds.origin.y.as_f32(),
        width: bounds.size.width.as_f32(),
        height: bounds.size.height.as_f32(),
        mode,
        display: window
            .display(cx)
            .and_then(|display| display.uuid().ok())
            .map(|id| id.to_string()),
    }
}

/// A saved placement as the bounds to open a window with, when its display
/// is still there and holds it (`044`).
fn restored(placement: &WindowPlacement, cx: &App) -> Option<(WindowBounds, Option<DisplayId>)> {
    let display = match &placement.display {
        Some(id) => cx
            .displays()
            .into_iter()
            .find(|display| display.uuid().is_ok_and(|uuid| uuid.to_string() == *id))?,
        None => cx.primary_display()?,
    };
    let on = display.bounds();
    if !placement.fits(
        on.origin.x.as_f32(),
        on.origin.y.as_f32(),
        on.size.width.as_f32(),
        on.size.height.as_f32(),
    ) {
        return None;
    }
    let bounds = Bounds::new(
        point(gpui_kit::px(placement.x), gpui_kit::px(placement.y)),
        gpui_kit::size(
            gpui_kit::px(placement.width),
            gpui_kit::px(placement.height),
        ),
    );
    let bounds = match placement.mode {
        WindowMode::Windowed => WindowBounds::Windowed(bounds),
        WindowMode::Maximized => WindowBounds::Maximized(bounds),
        WindowMode::Fullscreen => WindowBounds::Fullscreen(bounds),
    };
    Some((bounds, Some(display.id())))
}

/// Where the window over `boot` opens: where its workspace's window was
/// last (`044`); else beside the active window, offset down and right while
/// it stays on that window's display (`036` R11); else where the window
/// closed last was; else centred at the default size.
fn new_window_bounds(boot: &Boot, cx: &mut App) -> (WindowBounds, Option<DisplayId>) {
    let saved = boot
        .workspace
        .key()
        .and_then(|key| boot.state.load_layout(&key).ok().flatten())
        .and_then(|layout| layout.window);
    if let Some(found) = saved.and_then(|placement| restored(&placement, cx)) {
        return found;
    }
    let window_size = gpui_kit::size(size(theme::WINDOW_WIDTH), size(theme::WINDOW_HEIGHT));
    let offset = size(theme::NEW_WINDOW_OFFSET);
    let beside = cx.active_window().and_then(|active| {
        active
            .update(cx, |_, window, cx| {
                let origin = window.bounds().origin + point(offset, offset);
                let bounds = Bounds::new(origin, window_size);
                let display = window.display(cx)?.bounds();
                display.contains(&bounds.bottom_right()).then_some(bounds)
            })
            .ok()
            .flatten()
    });
    if let Some(bounds) = beside {
        return (WindowBounds::Windowed(bounds), None);
    }
    let last = boot.state.last_window().ok().flatten();
    if let Some(found) = last.and_then(|placement| restored(&placement, cx)) {
        return found;
    }
    let centred = Bounds::centered(None, window_size, cx);
    (WindowBounds::Windowed(centred), None)
}

/// A window over `boot`; it is there once the task is done.
pub(crate) fn open_main_window(boot: Boot, cx: &mut App) -> OpeningWindow {
    let (bounds, display_id) = new_window_bounds(&boot, cx);
    let options = WindowOptions {
        window_bounds: Some(bounds),
        display_id,
        // Linux pairs the window with the desktop entry of this name.
        app_id: Some(APP_ID.into()),
        window_min_size: Some(gpui_kit::size(
            size(theme::WINDOW_MIN_WIDTH),
            size(theme::WINDOW_MIN_HEIGHT),
        )),
        titlebar: Some(TitlebarOptions {
            title: Some(APP_NAME.into()),
            // Centre the macOS window buttons in the 40 px title bar.
            traffic_light_position: Some(point(
                size(theme::WINDOW_BUTTONS_X),
                size(theme::WINDOW_BUTTONS_Y),
            )),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Shell::new(boot, window, cx))
    })
}

pub(crate) type OpeningWindow = Task<gpui_kit::Result<(AnyWindowHandle, Entity<Shell>)>>;

/// Root view of a workspace window.
pub struct Shell {
    center: CenterTab,
    /// The tab that was active before `center`, for when that one closes.
    previous: CenterTab,
    /// The tabs shown, the latest last: where to go when a tab closes and
    /// `previous` is gone too.
    recent: Vec<CenterTab>,
    /// The title bar draws the menus: the platform shows none (`043`).
    pub(crate) in_window_menus: bool,
    /// The menu bar's open menu.
    pub(crate) menu_open: Option<menu_bar::OpenMenu>,
    editors: Entity<Editors>,
    diffs: Entity<Diffs>,
    /// The open merge editor tabs (`032`), and the next id.
    merges: Vec<(merge_view::MergeId, Entity<merge_view::MergeView>)>,
    next_merge: usize,
    /// The open outputs of background tasks (`073`).
    pub(crate) task_outputs: task_output::TaskOutputs,
    /// The open Create Pull Request dialog (`031`), and the last id given.
    pull_request: Option<(Entity<pull_request::PullRequest>, Subscription)>,
    next_pull_request: u64,
    graph: Entity<graph_view::Graph>,
    /// The Interactive Rebase tab, while open.
    rebase: Option<(Entity<rebase_view::RebaseScreen>, Subscription)>,
    /// The open Compare tab (`066`).
    compare: Option<compare_view::CompareTab>,
    /// The open plans (`069`), and the next tab's id.
    plan_tabs: Vec<plan_tab::PlanTab>,
    next_plan_tab: usize,
    diagram_tabs: Vec<diagram_tab::DiagramTab>,
    next_diagram_tab: usize,
    results_tabs: Vec<(results_tab::ResultsTabId, Entity<results_tab::ResultsTab>)>,
    next_results_tab: usize,
    /// Attempts that did not start, with why (`066` US1.6).
    failed_attempts: Vec<compare_view::FailedAttempt>,
    /// The open branch picker, over the window.
    picker: Option<Entity<branch_picker::BranchPicker>>,
    /// The open "Send to Session…" (`089`).
    send_picker: Option<Entity<send_to_session::SendPicker>>,
    terminals: terminals::TerminalList,
    /// The Tasks view (`033`).
    pub(crate) tasks: tasks_panel::Tasks,
    /// The tests, their results and the Tests view (`077`).
    pub(crate) tests: testing::Tests,
    /// The Timeline view (`034`).
    pub(crate) timeline: timeline_panel::TimelineView,
    /// The tab bars' scroll, one per group.
    tab_scrolls: [ScrollHandle; coris_workspace::groups::MAX_GROUPS],
    /// The editor groups of the center column (`011` US4).
    pub(crate) groups: coris_workspace::groups::Groups<CenterTab>,
    /// A border between groups is being dragged.
    group_drag: bool,
    /// Directories watched for the open files.
    doc_watched: BTreeSet<PathBuf>,
    right: RightTab,
    /// Agent sessions (`027`).
    agents: Entity<agent_sessions::AgentSessions>,
    /// The session whose row menu is open.
    /// The session whose row menu is open, and where (`037`).
    session_menu: Option<(coris_agent::SessionId, gpui_kit::Point<gpui_kit::Pixels>)>,
    /// Git blame of the open files (`018` US8).
    pub(crate) blame: blame_view::BlameState,
    /// The changed lines of the open files, and the place of the user's last
    /// edit (`068`).
    pub(crate) line_changes: line_changes::LineChanges,
    pub(crate) last_edit: Option<edit_commands::LastEdit>,
    /// The replacement in files that runs, and what the last one did (`072`).
    pub(crate) replacing: replacing::Replacing,
    /// The request to a language server that the user waits for, and how
    /// many there were (`075`).
    waiting: Option<changing::Waiting>,
    /// Saves that wait for their files to be formatted.
    saves: Vec<formatting::WaitingSave>,
    pub(crate) formatters: project_formatter::ProjectFormatters,
    rename: Option<rename_symbol::RenameField>,
    waits: u64,
    code_actions: code_actions::CodeActions,
    completing: completion_menu::Completing,
    hinting: parameter_hints::Hinting,
    /// The file tab whose right-click menu is open, and where.
    tab_menu: Option<(CenterTab, gpui_kit::Point<gpui_kit::Pixels>)>,
    /// The context menu of a file's text, while open (`084`).
    editor_menu: Option<editor_menu::OpenMenu>,
    /// The line comment being written, and the drag over line numbers
    /// (`030` US2).
    comment_field: Option<diff_comments::CommentField>,
    /// A finding of a code review that waits for its diff (`087`).
    finding_reveal: Option<diff_comments::Reveal>,
    comment_drag: Option<diff_comments::CommentDrag>,
    /// The session following moves the editor for, and its tab (`030`).
    follow_doc: Option<(coris_agent::SessionId, editor::DocId)>,
    /// A follow step is waiting on its timer.
    follow_timer: bool,
    /// The zoom menu of an image tab's status bar is open (`050` US2).
    zoom_menu: bool,
    /// Session groups folded in the sidebar, by `sessions::group_key`.
    collapsed_sessions: BTreeSet<String>,
    /// The sessions sidebar's Done group is open; folded at start (`027`
    /// FR-028).
    done_open: bool,
    /// The new session draft, until its first message (`027` US1b).
    draft: Option<Entity<new_session::NewSession>>,
    /// The session history popover, while open (`027` US7).
    history: Option<history::History>,
    /// The pictures of agents' tools (`088`).
    pictures: tool_pictures::Pictures,
    /// The agent whose usage popover is open (`ec65498`).
    agent_usage: Option<String>,
    /// The ways to log in, listed in that popover (`085`).
    login_menu: Option<agent_sessions::LoginMenu>,
    /// An agent started to say how one logs in to it.
    login_wanted: Option<String>,
    /// The split of the Chat tab, while open (`011`).
    split: Option<split::Split>,
    /// Whether the Settings tab is open, and its current section (`007`).
    settings_tab: bool,
    settings_section: settings_view::SettingsSection,
    /// The debounced save of changed sessions.
    save_task: Option<gpui_kit::Task<()>>,
    /// Writes the sessions beside the interface (`070`).
    session_writer: Arc<coris_workspace::session_writer::SessionWriter>,
    /// The last save failed, and the user was told.
    save_failed: bool,
    git: Entity<GitPanel>,
    files: Entity<FilesPanel>,
    search: Entity<SearchPanel>,
    references: Entity<references::ReferencesPanel>,
    /// The open peeks, one per tab, and the question that opens the next.
    peeks: Vec<peek::OpenPeek>,
    peek_asking: Option<Task<()>>,
    /// The file of a diff, lent to its servers for the question asked there.
    diff_asked: Option<PathBuf>,
    /// F4 goes through the references, not the search results: the list
    /// used last.
    step_references: bool,
    workspace: Workspace,
    settings: SettingsStore,
    state: Rc<StateStore>,
    /// Where the window is now, kept for when it closes (`044`).
    placement: Option<WindowPlacement>,
    watcher: Option<SharedWatcher>,
    /// Directories watched for changes to settings files.
    settings_watched: BTreeSet<PathBuf>,
    /// Whether each available folder was trusted when the git panel last
    /// read it; another window may change that (`036` R10).
    trusted_seen: Vec<bool>,
    /// What the folders bring for agents (`091`).
    contents: folder_contents::FolderContents,
    /// How many times this window drew itself (`036` SC-006).
    #[cfg(test)]
    renders: std::cell::Cell<usize>,
    /// What went wrong at start, shown one at a time in the window banner
    /// until dismissed; what fails later shows in a toast (`error_toast`).
    notices: Vec<String>,
    /// This window, for toasts shown where no `Window` is at hand.
    window: AnyWindowHandle,
    /// Holds the keys when nothing inside has focus, so window-wide
    /// bindings (Ctrl K, Ctrl ,) work from the start (`008`).
    focus: gpui_kit::FocusHandle,
    /// The focused view that the last render did not find drawn, until the
    /// next render shows whether it came back (`reclaim_lost_focus`).
    lost_focus: std::cell::Cell<Option<gpui_kit::FocusHandle>>,
    /// The command palette, while open (`008`).
    palette: Option<Entity<palette::Palette>>,
    /// Each folder's files from the palette's last finished walk, shown at
    /// the next open while a new walk runs (`008` research R4).
    file_index: Vec<(PathBuf, Vec<Arc<Vec<coris_workspace::palette::Candidate>>>)>,
    /// Palette recents of a workspace with no key, for this window only.
    palette_recent: Vec<coris_workspace::palette::ItemKey>,
    /// The palette's SYMBOLS; filled by language servers from `019-lsp`.
    palette_symbols: Vec<palette::PaletteSymbol>,
    /// The places this window showed, for Go Back and Go Forward (`008`).
    nav: coris_workspace::nav::History,
    /// Going back or forward is showing a place: it is not a new one.
    nav_replaying: bool,
    /// A commit message asked of a session: its id, the repository root and
    /// where the session's entries stood when the prompt went (`004` FR-014).
    /// Hidden by Toggle sessions sidebar, and by Toggle right sidebar
    /// outside a split, for the window's life (`017` research R9).
    sessions_hidden: bool,
    /// The widths of the sessions and right sidebars (`003` US6).
    sessions_width: f32,
    right_width: f32,
    /// The height of the PROBLEMS panel.
    problems_height: f32,
    /// The panel whose border is being dragged, and its size before.
    panel_drag: Option<(panels::Side, f32)>,
    /// Sessions whose permission dialog waits for the open dialog to close,
    /// oldest first (`013` FR-008c).
    waiting_permissions: std::collections::VecDeque<coris_agent::SessionId>,
    right_hidden: bool,
    /// The Keymap page and `keymap.json` (`017`).
    keymap: keymap_view::KeymapPage,
    general: general_view::GeneralPage,
    git_page: git_settings_view::GitPage,
    permissions_page: permissions_view::PermissionsPage,
    mcp_page: mcp_view::McpPage,
    mcp: mcp_view::McpModel,
    /// The window's language servers (`019`).
    lsp: Entity<lsp::LspModel>,
    /// The language servers panel, while open.
    lsp_panel: Option<lsp_panel::LspPanel>,
    /// The folders expanded in that panel.
    lsp_expanded: std::collections::HashSet<PathBuf>,
    /// `appearance` as last read (`016`), and the picker of themes, which
    /// draws the windows with another one while open.
    appearance: coris_settings::AppearanceSettings,
    theme_picker: Option<Entity<theme_picker::ThemePicker>>,
    /// The fonts, sizes and layout the kept row heights were measured with.
    drawn_with: (Fonts, themes::Metrics),
    /// The menus of the Appearance page.
    selects: appearance_view::Selects,
    /// What a task asks before it runs (`076`), while open.
    task_prompt: Option<Entity<task_prompt::TaskPrompt>>,
    /// The PROBLEMS panel is open under the editor (`019` US3).
    problems: Option<problems::Problems>,
    problems_view: problems::ProblemsView,
    /// The welcome screen's state (`009`).
    welcome: welcome::Welcome,
    /// Where the Untitled workspaces are kept (`060`).
    untitled_dir: PathBuf,
    /// The agent-line bars being worked out, one per file (`012` US2);
    /// a newer one replaces the older.
    agent_line_tasks: HashMap<editor::DocId, gpui_kit::Task<()>>,
    /// The selected session and its review revision the bars show.
    agent_lines_seen: Option<(Option<coris_agent::SessionId>, u64)>,
}

impl Shell {
    fn new(boot: Boot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let agents = cx.new(|cx| {
            let mut agents = agent_sessions::AgentSessions::new(
                boot.settings.agents(),
                Self::initial_agent_env(window),
                boot.agents_dir.clone(),
            );
            agents.pull_chip = Some(cx.focus_handle().tab_stop(true).tab_index(0));
            agents
        });
        if let Some(adapters) = adapter_updates::AdapterUpdates::global(cx) {
            let declined = adapters.read(cx).declined();
            agents.update(cx, |a, _| a.set_declined(declined));
            cx.observe(&adapters, |_, _, cx| cx.notify()).detach();
        }
        agents.update(cx, |a, _| a.set_last_options(boot.state.agent_options()));
        Self::init_agents(&agents, window, cx);
        let diagrams = diagrams::Diagrams::global(cx);
        cx.subscribe(&diagrams, |this, _, settled, cx| {
            this.diagram_settled(settled, cx)
        })
        .detach();
        cx.observe(&agents, |this, _, cx| {
            this.agent_lines_follow(cx);
            this.task_outputs_follow(cx);
            this.timeline_edits(cx);
            this.after_turn_look(cx);
        })
        .detach();
        let watcher = boot.watch.then(|| Self::watch(window, cx)).flatten();
        let files =
            cx.new(|cx| FilesPanel::new(&boot.workspace, &boot.settings, watcher.clone(), cx));
        cx.subscribe_in(
            &files,
            window,
            |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::AddFolder => this.pick_folder_to_add(window, cx),
                FilesEvent::RemoveFolder(id) => this.request_remove_folder(*id, window, cx),
                FilesEvent::ShowContents(root) => this.open_folder_contents(root, cx),
                FilesEvent::OpenToSide(path) => this.open_to_side(path.clone(), window, cx),
                FilesEvent::Reveal(path) => this.reveal_in_os(path.clone(), window, cx),
                FilesEvent::Terminal(dir) => this.new_terminal_in(dir.clone(), window, cx),
                FilesEvent::FindInFolder { project, rel } => {
                    this.find_in_folder(*project, rel, window, cx)
                }
                FilesEvent::Delete { root, rel } => {
                    this.request_delete_entry(root.clone(), rel.clone(), window, cx)
                }
                FilesEvent::Renamed { from, to } => this.entry_renamed(from, to, window, cx),
                FilesEvent::Changed => this.save_layout(cx),
                // From the Explorer a Markdown file opens rendered.
                FilesEvent::Open(path) => this.open_file_preview(path.clone(), window, cx),
            },
        )
        .detach();
        let search = cx.new(|cx| SearchPanel::new(window, cx));
        cx.subscribe_in(
            &search,
            window,
            |this, _, event: &SearchEvent, window, cx| match event {
                SearchEvent::Open(found) => {
                    this.step_references = false;
                    let focus = window.focused(cx).filter(|_| !found.leave);
                    this.open_match(found.clone(), window, cx);
                    if let Some(focus) = focus {
                        window.focus(&focus, cx);
                    }
                }
                SearchEvent::Replace(request) => this.request_replace(request.clone(), window, cx),
                SearchEvent::StopReplacing => this.stop_replacing(),
                SearchEvent::ShowFailures => this.show_failures(window, cx),
                SearchEvent::Send(listing) => this.send_results(listing, window, cx),
                SearchEvent::OpenTab(listing) => {
                    this.open_results(listing.clone(), None, window, cx);
                }
                SearchEvent::NewTab => this.new_search_editor(window, cx),
                SearchEvent::SendMatch(listing) => this.send_match(listing, window, cx),
                SearchEvent::Cleared => {
                    this.step_references = false;
                    this.editors
                        .update(cx, |editors, cx| editors.clear_matches(false, cx))
                }
            },
        )
        .detach();
        let references = cx.new(|cx| references::ReferencesPanel::new(files.clone(), cx));
        cx.subscribe_in(&references, window, |this, _, event, window, cx| {
            this.on_references(event, window, cx)
        })
        .detach();
        let diffs = cx.new(|_| Diffs::new());
        cx.observe_in(&diffs, window, |this, _, window, cx| {
            commanding::tabs_changed(this, cx);
            this.peeks_follow_diffs(window, cx);
            this.reveal_finding(window, cx);
            cx.notify()
        })
        .detach();
        if let Some(updates) = update_model::UpdateModel::global(cx) {
            cx.observe(&updates, |_, _, cx| cx.notify()).detach();
        }
        let graph = cx.new(graph_view::Graph::new);
        cx.observe(&graph, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(
            &graph,
            window,
            |this, _, _: &graph_view::GraphLoaded, window, cx| this.graph_loaded(window, cx),
        )
        .detach();
        let editors = cx.new(|_| Editors::new());
        search.update(cx, |search, _| search.set_editors(editors.downgrade()));
        cx.subscribe_in(
            &editors,
            window,
            |this, _, event: &EditorsEvent, window, cx| match event {
                EditorsEvent::Changed => {
                    this.replacing_opened(window, cx);
                    // A file opened or read again from disk.
                    this.refresh_agent_lines(None, cx);
                    this.lsp_sync_docs(cx);
                    this.blame_prune(cx);
                    this.line_changes_prune(cx);
                    this.tests_docs_changed(cx);
                    this.code_actions_prune(cx);
                    this.peeks_follow(window, cx);
                    this.follow_completion(cx);
                    this.follow_hints(cx);
                    this.line_changes_active(cx);
                    this.groups_follow(cx);
                    this.save_layout(cx);
                    commanding::tabs_changed(this, cx);
                    cx.notify();
                }
                EditorsEvent::Edited { id, user } => {
                    this.refresh_agent_lines(Some(*id), cx);
                    this.lsp_edited(*id, cx);
                    this.findings_edited(*id, cx);
                    this.peeks_follow(window, cx);
                    this.blame_edited(*id, cx);
                    this.line_changes_edited(*id, cx);
                    this.refresh_test_marks(Some(*id), test_marks::EDIT_REST, cx);
                    if *user {
                        this.note_edit(*id, cx);
                    }
                }
                EditorsEvent::Saved(id) => {
                    this.lsp_saved(*id, cx);
                    this.tests_saved(*id, cx);
                    this.findings_edited(*id, cx);
                }
                EditorsEvent::UserSaved { path, text } => {
                    this.timeline_saved(path, text.clone(), cx)
                }
                EditorsEvent::Notice(message) => {
                    crate::toast::show(crate::toast::Toast::note(message.clone()), window, cx)
                }
            },
        )
        .detach();
        cx.observe(&editors, |this, _, cx| {
            this.follow_bulb(cx);
            cx.notify()
        })
        .detach();
        // Keys with a binding never reach the text's own listeners.
        cx.observe_keystrokes(|this, _, _, cx| this.drop_notes(cx))
            .detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                windows::Windows::activated(window.window_handle(), cx);
                // Trust given in another window, or a worktree made outside,
                // while this one was behind.
                this.refresh_trust(window, cx);
                // An answer about a formatter given there counts here too.
                this.formatters_follow(window, cx);
                command_link::refresh(cx);
                cx.defer(github::activated);
                // macOS does not tell when its choice changes (`016`).
                gpui_kit::base::apply_system_reduce_motion(cx);
                // The menus are this window's now (`036` FR-010).
                this.sync_menus(window, cx);
                // Changes made outside while the window was in the background.
                this.git
                    .update(cx, |git, cx| git.reload_all_status(window, cx));
            } else {
                this.editors
                    .update(cx, |editors, cx| editors.auto_save_all(cx));
            }
        })
        .detach();
        let shell_handle = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            shell_handle
                .update(cx, |shell, cx| shell.close_requested(window, cx))
                .unwrap_or(true)
        });
        let mut shell = Self {
            center: CenterTab::Chat,
            previous: CenterTab::Chat,
            recent: Vec::new(),
            in_window_menus: menu_bar::in_window(),
            menu_open: None,
            editors,
            diffs,
            merges: Vec::new(),
            task_outputs: Default::default(),
            next_merge: 0,
            pull_request: None,
            next_pull_request: 0,
            graph,
            rebase: None,
            compare: None,
            plan_tabs: Vec::new(),
            next_plan_tab: 0,
            diagram_tabs: Vec::new(),
            next_diagram_tab: 0,
            results_tabs: Vec::new(),
            next_results_tab: 0,
            failed_attempts: Vec::new(),
            picker: None,
            send_picker: None,
            terminals: terminals::TerminalList::new(),
            tasks: tasks_panel::Tasks::new(cx),
            tests: testing::Tests::new(boot.agents_dir.with_file_name("test-reporters"), cx),
            timeline: timeline_panel::TimelineView::new(boot.local_history.clone()),
            tab_scrolls: Default::default(),
            groups: Default::default(),
            group_drag: false,
            doc_watched: BTreeSet::new(),
            right: RightTab::Files,
            agents,
            session_menu: None,
            collapsed_sessions: BTreeSet::new(),
            done_open: false,
            draft: None,
            tab_menu: None,
            editor_menu: None,
            comment_field: None,
            finding_reveal: None,
            comment_drag: None,
            follow_doc: None,
            follow_timer: false,
            zoom_menu: false,
            blame: blame_view::BlameState::default(),
            line_changes: Default::default(),
            last_edit: None,
            replacing: Default::default(),
            waiting: None,
            saves: Vec::new(),
            formatters: Default::default(),
            rename: None,
            waits: 0,
            code_actions: Default::default(),
            completing: Default::default(),
            hinting: Default::default(),
            history: None,
            pictures: tool_pictures::Pictures::default(),
            agent_usage: None,
            login_menu: None,
            login_wanted: None,
            split: None,
            settings_tab: false,
            settings_section: settings_view::SettingsSection::default(),
            save_task: None,
            session_writer: Arc::new(boot.state.session_writer()),
            save_failed: false,
            git: cx.new(|cx| GitPanel::new(Vec::new(), window, cx)),
            files,
            search,
            references,
            peeks: Vec::new(),
            peek_asking: None,
            diff_asked: None,
            step_references: false,
            workspace: boot.workspace,
            settings: boot.settings,
            state: boot.state,
            placement: Some(placement_of(window, cx)),
            watcher,
            trusted_seen: Vec::new(),
            contents: Default::default(),
            #[cfg(test)]
            renders: std::cell::Cell::new(0),
            settings_watched: BTreeSet::new(),
            notices: boot.notices,
            window: window.window_handle(),
            focus: cx.focus_handle(),
            lost_focus: std::cell::Cell::new(None),
            palette: None,
            file_index: Vec::new(),
            palette_recent: Vec::new(),
            palette_symbols: Vec::new(),
            nav: coris_workspace::nav::History::default(),
            nav_replaying: false,
            sessions_hidden: false,
            sessions_width: coris_workspace::SESSIONS_PANEL.default,
            right_width: coris_workspace::RIGHT_PANEL.default,
            problems_height: coris_workspace::PROBLEMS_PANEL.default,
            panel_drag: None,
            waiting_permissions: Default::default(),
            right_hidden: false,
            keymap: keymap_view::KeymapPage::default(),
            general: general_view::GeneralPage::default(),
            git_page: git_settings_view::GitPage::default(),
            permissions_page: permissions_view::PermissionsPage::default(),
            mcp_page: mcp_view::McpPage::default(),
            mcp: mcp_view::McpModel::default(),
            lsp: Self::init_lsp(cx),
            appearance: Default::default(),
            drawn_with: (cx.global::<Fonts>().clone(), themes::metrics()),
            selects: appearance_view::Selects::new(cx),
            theme_picker: None,
            task_prompt: None,
            lsp_panel: None,
            lsp_expanded: Default::default(),
            problems: None,
            problems_view: problems::ProblemsView::new(window, cx),
            welcome: welcome::Welcome::default(),
            untitled_dir: boot.untitled_dir.clone(),
            agent_line_tasks: HashMap::new(),
            agent_lines_seen: None,
        };
        shell.lsp_read_expanded();
        // File tabs show each file's git status (`012` US3).
        cx.observe(&shell.git, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&shell.git, window, |this, _, ask: &AskTrust, window, cx| {
            let (folder, then) = (ask.folder.clone(), ask.then.clone());
            this.ask_trust_for_git(folder, &ask.name, then, window, cx)
        })
        .detach();
        cx.subscribe(&shell.git, |this, _, event: &git_panel::OpenDiff, cx| {
            this.open_diff(event.clone(), cx)
        })
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::OpenMerge, window, cx| {
                this.open_merge(event.clone(), window, cx)
            },
        )
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::OpenFile, window, cx| {
                this.open_file_preview(event.0.clone(), window, cx)
            },
        )
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::StatusChanged, window, cx| {
                this.git_page_status_changed(event.0, window, cx);
                this.diffs_status_changed(event.0, cx);
                this.graph_status_changed(event.0, cx);
                // A save or a new HEAD changes the blame (FR-020).
                this.blame_active(true, cx);
                this.line_changes_active(cx);
                this.rebase_status_changed(event.0, cx);
                this.merges_status_changed(event.0, cx);
                if let Some(root) = this.git.read(cx).repos.get(event.0).map(|b| b.root.clone()) {
                    this.timeline_repo_changed(&root, cx);
                }
                // A refresh or a fetch may have merged a session's branch.
                this.sweep_merged_worktrees(window, cx);
            },
        )
        .detach();
        // The language server installs every window shares (`053`).
        shell.listen_installs(window, cx);
        // Choices made on system notifications (`014` US5).
        if let Some(mut choices) = shell.general.notice_choices.take() {
            cx.spawn_in(window, async move |this, cx| {
                use futures::StreamExt as _;
                while let Some(action) = choices.next().await {
                    if this
                        .update_in(cx, |this, window, cx| {
                            this.notice_action(action, window, cx)
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        }
        cx.subscribe(&shell.git, |this, _, event: &git_panel::OpenGraph, cx| {
            this.open_graph(event.0, cx)
        })
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::OpenBranchPicker, window, cx| {
                this.open_branch_picker(event.0, window, cx)
            },
        )
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::OpenStashPrompt, window, cx| {
                this.open_stash_prompt(event.repo, event.scope, window, cx)
            },
        )
        .detach();
        cx.subscribe(
            &shell.git,
            |this, _, event: &git_panel::BranchOpFinished, cx| this.branch_op_finished(event, cx),
        )
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::DraftMessage, window, cx| {
                this.draft_message(event, window, cx)
            },
        )
        .detach();
        cx.subscribe_in(
            &shell.git,
            window,
            |this, _, event: &git_panel::PushedTo, window, cx| this.pushed_to(event, window, cx),
        )
        .detach();
        cx.subscribe(&shell.git, |this, _, event: &git_panel::StopDraft, cx| {
            let tag = agent_sessions::DraftTag::Commit(event.0.clone());
            this.agents.update(cx, |a, cx| a.stop_draft(&tag, cx));
        })
        .detach();
        windows::Windows::register(
            window.window_handle(),
            cx.weak_entity(),
            &shell.agents,
            &shell.workspace,
            cx,
        );
        shell.focus.focus(window, cx);
        shell.init_keymap(window, cx);
        shell.init_general(window, cx);
        shell.init_git_page(window, cx);
        shell.init_permissions_page(window, cx);
        shell.sync_settings_watches();
        cx.observe_global::<Appearance>(|this, cx| this.recolor(cx))
            .detach();
        shell.sync_editor_settings(cx);
        shell.sync_search(cx);
        shell.sync_tasks(cx);
        shell.sync_git(window, cx);
        // Sessions first: the saved split names them.
        shell.restore_sessions(window, cx);
        shell.sweep_merged_worktrees(window, cx);
        shell.apply_saved_layout(window, cx);
        cx.observe_window_bounds(window, |this, window, cx| {
            this.placement = Some(placement_of(window, cx));
        })
        .detach();
        shell
    }

    /// Whether each available workspace folder, and each one added to a
    /// session, is trusted now.
    fn trusted_now(&self, cx: &gpui_kit::App) -> Vec<bool> {
        self.workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| p.root.clone())
            .chain(self.agents.read(cx).added_folders())
            .map(|root| self.state.is_trusted(&root).unwrap_or(false))
            .collect()
    }

    /// Reads trust and the worktrees again; the git panel and the sessions'
    /// policies follow when another window changed trust, or a worktree was
    /// added or removed outside.
    fn refresh_trust(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sources = self.git_sources();
        let shown = self.git.read(cx).repos.iter().map(|b| &b.root);
        if self.trusted_now(cx) != self.trusted_seen || !shown.eq(sources.iter().map(|s| &s.root)) {
            self.sync_git(window, cx);
        } else if self.answered_elsewhere() {
            self.refresh_policies(cx);
        }
        self.questions_follow(window, cx);
        self.look_at_folders_again(cx);
    }

    fn git_sources(&self) -> Vec<git_panel::Source> {
        let projects: Vec<(String, PathBuf)> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| (p.name.clone(), p.root.clone()))
            .collect();
        git_panel::sources(&projects, |folder| {
            self.state.is_trusted(folder).unwrap_or(false)
        })
    }

    /// Gives the git panel one repository per workspace folder in a
    /// repository, each followed by its linked worktrees.
    pub(crate) fn sync_git(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.trusted_seen = self.trusted_now(cx);
        let sources = self.git_sources();
        self.git
            .update(cx, |git, cx| git.set_sources(sources, window, cx));
        // The folders or their trust changed: so did the sessions' policies.
        self.refresh_policies(cx);
        // The Tasks view lists the worktrees the git panel lists.
        self.sync_tasks(cx);
        self.formatters_follow(window, cx);
    }

    /// Starts the file watcher; its events arrive in [`Shell::on_fs_event`].
    fn watch(window: &Window, cx: &mut Context<Self>) -> Option<SharedWatcher> {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let watcher = Watcher::new(move |event| {
            let _ = tx.unbounded_send(event);
        })
        .ok()?;
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this
                    .update_in(cx, |this, window, cx| this.on_fs_event(event, window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(Rc::new(RefCell::new(watcher)))
    }

    pub(crate) fn on_fs_event(
        &mut self,
        event: FsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reload_settings_in(&event, cx);
        self.sync_editor_settings(cx);
        self.editors
            .update(cx, |e, cx| e.apply_word_wrap(window, cx));
        let agents = self.settings.agents();
        self.agents.update(cx, |a, cx| {
            a.set_user_agents(agents);
            cx.notify();
        });
        if let FsEvent::DirChanged(dir) = &event {
            self.editors
                .update(cx, |editors, cx| editors.on_dir_changed(dir, window, cx));
            self.git
                .update(cx, |git, cx| git.on_dir_changed(dir, window, cx));
            self.tasks_dir_changed(dir, cx);
            self.contents_dir_changed(dir, cx);
            self.tests_dir_changed(dir, cx);
            self.timeline_dir_changed(dir, cx);
            self.lsp_dir_changed(dir, cx);
            self.peeks_dir_changed(dir, window, cx);
            self.findings_touched(
                |path| path.parent() == Some(dir),
                agent_sessions::findings::EDIT_REST,
                cx,
            );
        }
        if let FsEvent::Error(_) = &event {
            self.git
                .update(cx, |git, cx| git.reload_all_status(window, cx));
        }
        self.files
            .update(cx, |files, cx| files.on_fs_event(event, cx));
    }

    /// Watches the folders that hold settings files, so an edit applies at once.
    /// Returns the directories newly watched.
    pub(crate) fn sync_settings_watches(&mut self) -> Vec<PathBuf> {
        let Some(watcher) = self.watcher.clone() else {
            return Vec::new();
        };
        let wanted: BTreeSet<PathBuf> = self
            .settings
            .watched_files()
            .iter()
            .filter_map(|file| file.parent().map(PathBuf::from))
            .filter(|dir| dir.is_dir())
            .collect();
        let mut watcher = watcher.borrow_mut();
        for dir in self.settings_watched.difference(&wanted) {
            watcher.unwatch_dir(dir);
        }
        let added: Vec<PathBuf> = wanted.difference(&self.settings_watched).cloned().collect();
        for dir in &added {
            let _ = watcher.watch_dir(dir);
        }
        self.settings_watched = wanted;
        added
    }

    pub(crate) fn select_center(&mut self, tab: CenterTab, cx: &mut Context<Self>) {
        if tab != self.center {
            // Leaving a file: its place keeps the line the caret was on.
            self.nav_sync(cx);
            self.previous = self.center;
        }
        if tab == CenterTab::Settings {
            command_link::refresh(cx);
        }
        self.center = tab;
        // What was opened shows.
        self.problems_view.maximized = false;
        self.recent.retain(|t| *t != tab);
        self.recent.push(tab);
        self.groups_show(tab);
        if matches!(
            tab,
            CenterTab::Diff(_)
                | CenterTab::Merge(_)
                | CenterTab::Plan(_)
                | CenterTab::Diagram(_)
                | CenterTab::Results(_)
                | CenterTab::TaskOutput(_)
                | CenterTab::Contents(_)
        ) {
            self.scroll_to_tab(tab, cx);
        }
        self.record_place(cx);
        self.blame_active(false, cx);
        self.line_changes_active(cx);
        self.follow_bulb(cx);
        self.timeline_follow(cx);
        cx.notify();
    }

    pub(crate) fn select_right(&mut self, tab: RightTab, cx: &mut Context<Self>) {
        self.right = tab;
        if tab == RightTab::Tests {
            self.want_all_tests(cx);
        }
        self.save_layout(cx);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        self.renders.set(self.renders.get() + 1);
        self.pictures.next_frame();
        self.reclaim_hidden_focus(window, cx);
        self.sync_menus(window, cx);
        self.sync_terminal_panes(cx);
        let menu_bar = self.menu_bar(window, cx);
        // No workspace: the welcome screen, and none of the actions that
        // need one (`009` R2).
        let welcome = self.shows_welcome();
        let has_workspace = !self.workspace.projects.is_empty();
        let fonts = cx.global::<Fonts>().clone();
        let graph_status = matches!(self.center, CenterTab::Graph | CenterTab::Rebase)
            .then(|| self.graph_status(cx))
            .flatten();
        let rebase_status = self.rebase_status(cx);
        let merge_status = self.merge_status(cx);
        // A call to a remote, from any block: the status bar shows it runs.
        let git_remote = self
            .git
            .read(cx)
            .repos
            .iter()
            .find_map(|b| b.running.as_ref()?.remote_label());
        let in_settings = self.center == CenterTab::Settings;
        let keymap_written = self
            .keymap
            .written
            .as_deref()
            .filter(|_| self.settings_section == settings_view::SettingsSection::Keymap);
        let settings_status = in_settings.then(|| {
            if self.settings_section == settings_view::SettingsSection::General {
                return self
                    .settings
                    .file(self.general.scope_for_settings())
                    .map(settings_view::short_path);
            }
            if self.settings_section == settings_view::SettingsSection::Git {
                return self.git_saved_to();
            }
            if self.settings_section == settings_view::SettingsSection::Permissions {
                return self.permissions_saved_to();
            }
            keymap_written
                .or(self.settings.last_written())
                .map(settings_view::short_path)
        });
        let pane_branches = self.pane_branches(cx);
        // A menu item is enabled while its handler is registered (`035` R2).
        let has_file = self.active_doc().is_some();
        let can_close_tab = has_file
            || matches!(
                self.center,
                CenterTab::Diff(_)
                    | CenterTab::Merge(_)
                    | CenterTab::Rebase
                    | CenterTab::Settings
                    | CenterTab::Compare
                    | CenterTab::Plan(_)
                    | CenterTab::Diagram(_)
                    | CenterTab::Results(_)
                    | CenterTab::TaskOutput(_)
                    | CenterTab::Contents(_)
            );
        let merge_active = matches!(self.center, CenterTab::Merge(_));
        let has_repo = !self.git.read(cx).repos.is_empty();
        let (can_back, can_forward) = (self.nav.can_back(), self.nav.can_forward());
        // A file, diff or the graph moves to a new group; anything else
        // splits the chat, once (`011`).
        let can_split = has_workspace
            && (self.split.is_none()
                || groups_view::movable(self.group_active(self.groups.focused())));
        div()
            .id("shell")
            .key_context(editing::CONTEXT)
            // The system tells the element with the focus only; the pointer
            // may be on another terminal (`071` R5).
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui_kit::ModifiersChangedEvent, _, cx| {
                    for tab in &this.terminals.tabs {
                        tab.pane
                            .update(cx, |p, cx| p.modifiers_changed(&event.modifiers, cx));
                    }
                },
            ))
            .map(|el| self.menu_handlers(el, cx))
            .when(has_file, |el| {
                el.on_action(
                    cx.listener(|this, _: &editing::Save, window, cx| this.save(window, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &menus::SaveWithoutFormatting, _, cx| {
                        this.save_as_it_is(cx)
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &editing::ToggleWordWrap, window, cx| {
                        this.toggle_word_wrap(window, cx)
                    }),
                )
                .on_action(
                    cx.listener(|this, _: &editing::ToggleFileBlame, window, cx| {
                        this.toggle_file_blame(window, cx)
                    }),
                )
                .on_action(cx.listener(|this, _: &editing::CopyRemoteUrl, window, cx| {
                    if let Some(doc) = this.active_doc() {
                        this.copy_remote_url(doc, window, cx)
                    }
                }))
                .on_action(cx.listener(
                    |this, _: &palette::GoToSymbolInEditor, window, cx| {
                        this.open_palette_symbols(window, cx)
                    },
                ))
            })
            .on_action(
                cx.listener(|this, _: &editing::ToggleMarkdownPreview, window, cx| {
                    this.toggle_markdown_preview(window, cx)
                }),
            )
            .when(has_workspace, |el| {
                el.on_action(
                    cx.listener(|this, _: &terminals::ShowTerminal, window, cx| {
                        this.show_terminal(window, cx)
                    }),
                )
                .on_action(cx.listener(
                    |this, _: &terminals::NewTerminal, window, cx| this.new_terminal(window, cx),
                ))
            })
            .when(has_repo, |el| {
                el.on_action(cx.listener(|this, _: &graph_view::ShowGraph, window, cx| {
                    this.show_graph(window, cx)
                }))
            })
            .when(can_split, |el| {
                el.on_action(cx.listener(|this, _: &split::SplitRight, window, cx| {
                    this.split_group_right(this.groups.focused(), window, cx)
                }))
            })
            .on_action(
                cx.listener(|this, _: &settings_view::OpenSettings, _, cx| this.open_settings(cx)),
            )
            .on_action(
                cx.listener(|this, _: &theme_picker::SelectTheme, window, cx| {
                    this.open_theme_picker(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &palette::TogglePalette, window, cx| {
                this.toggle_palette(window, cx)
            }))
            .on_action(cx.listener(|this, _: &palette::OpenCommands, window, cx| {
                this.open_palette_commands(window, cx)
            }))
            .on_action(cx.listener(|this, _: &palette::GoToFile, window, cx| {
                this.open_palette_files(window, cx)
            }))
            .on_action(cx.listener(|this, _: &palette::OpenRecent, window, cx| {
                this.open_palette_recent(window, cx)
            }))
            .when(can_back, |el| {
                el.on_action(
                    cx.listener(|this, _: &palette::GoBack, window, cx| this.go_back(window, cx)),
                )
            })
            .when(can_forward, |el| {
                el.on_action(cx.listener(|this, _: &palette::GoForward, window, cx| {
                    this.go_forward(window, cx)
                }))
            })
            .when(has_workspace, |el| {
                el.on_action(
                    cx.listener(|this, _: &agent_sessions::NewSession, window, cx| {
                        this.open_new_session(window, cx)
                    }),
                )
            })
            .on_action(
                cx.listener(|this, _: &agent_sessions::NextWaitingSession, window, cx| {
                    this.select_next_waiting(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleSessionsSidebar, _, cx| {
                this.toggle_sessions_sidebar(cx)
            }))
            .on_action(
                cx.listener(|this, _: &ToggleRightSidebar, _, cx| this.toggle_right_sidebar(cx)),
            )
            .on_action(
                cx.listener(|this, _: &agent_sessions::KeepAgentHunk, _, cx| {
                    if !this.keep_agent_hunk(cx) {
                        cx.propagate();
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &agent_sessions::RejectAgentHunk, window, cx| {
                    if !this.reject_agent_hunk(window, cx) {
                        cx.propagate();
                    }
                }),
            )
            .when(self.lsp_panel.is_some(), |this| {
                this.capture_key_down(cx.listener(
                    |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            this.close_lsp_panel(window, cx);
                            cx.stop_propagation();
                        }
                    },
                ))
            })
            .when(self.pictures.large.is_some(), |this| {
                this.capture_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_picture(cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .when(self.agent_usage.is_some(), |this| {
                this.capture_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_agent_usage(cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .when(has_workspace, |el| {
                el.on_action(cx.listener(Self::find_in_workspace))
                    .on_action(cx.listener(Self::replace_in_files))
                    .when(self.can_undo_files().is_ok(), |el| {
                        el.on_action(cx.listener(
                            |this, _: &searching::UndoFilesChange, window, cx| {
                                this.undo_files_change(window, cx)
                            },
                        ))
                    })
                    .when(self.can_send_results(cx).is_ok(), |el| {
                        el.on_action(cx.listener(
                            |this, _: &searching::SendResultsToAgent, window, cx| {
                                this.send_search_results(window, cx)
                            },
                        ))
                        .on_action(cx.listener(
                            |this, _: &searching::OpenResultsInEditor, window, cx| {
                                this.open_search_results(window, cx)
                            },
                        ))
                    })
                    .on_action(
                        cx.listener(|this, _: &searching::NewSearchEditor, window, cx| {
                            this.new_search_editor(window, cx)
                        }),
                    )
                    .on_action(cx.listener(Self::next_match))
                    .on_action(cx.listener(Self::previous_match))
            })
            // Esc closes the menu bar's open menu (`043`).
            .when(self.menu_open.is_some(), |el| {
                el.on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" {
                        this.menu_open = None;
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
            })
            .when(merge_active, |el| {
                el.on_action(cx.listener(|this, _: &editing::Save, _, cx| this.save_merge(cx)))
                    .on_action(
                        cx.listener(|this, _: &menus::SaveWithoutFormatting, _, cx| {
                            this.save_merge(cx)
                        }),
                    )
            })
            .when(can_close_tab, |el| {
                el.on_action(cx.listener(|this, _: &editing::CloseTab, window, cx| {
                    if let Some(id) = this.active_doc() {
                        this.request_close(id, window, cx);
                    } else if let CenterTab::Diff(id) = this.center {
                        this.close_diff(id, cx);
                        this.focus_center(window, cx);
                    } else if let CenterTab::Merge(id) = this.center {
                        this.request_close_merges(vec![id], window, cx);
                    } else if let CenterTab::TaskOutput(id) = this.center {
                        this.close_task_output(id, cx);
                        this.focus_center(window, cx);
                    } else if let CenterTab::Contents(id) = this.center {
                        this.close_contents(id, window, cx);
                        this.focus_center(window, cx);
                    } else if this.center == CenterTab::Rebase {
                        this.close_rebase_tab(cx);
                        this.focus_center(window, cx);
                    } else if let CenterTab::Plan(id) = this.center {
                        this.close_plan_tab(id, cx);
                        this.focus_center(window, cx);
                    } else if let CenterTab::Diagram(id) = this.center {
                        this.close_diagram_tab(id, cx);
                        this.focus_center(window, cx);
                    } else if let CenterTab::Results(id) = this.center {
                        this.close_results_tab(id, cx);
                        this.focus_center(window, cx);
                    } else if this.center == CenterTab::Compare {
                        this.close_compare(cx);
                        this.focus_center(window, cx);
                    } else if this.center == CenterTab::Settings {
                        this.close_settings(cx);
                        this.focus_center(window, cx);
                    }
                }))
            })
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .relative()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .font_family(fonts.ui)
            .text_size(theme::text(theme::TEXT_BASE))
            // An empty child holds the shell's focus, so a click elsewhere
            // in the shell does not take it.
            .child(div().track_focus(&self.focus))
            .map(|el| {
                if welcome {
                    el.child(title_bar::welcome(menu_bar))
                } else {
                    el.child(title_bar::render(
                        &self.workspace,
                        (self.nav.can_back(), self.nav.can_forward()),
                        (
                            !self.sessions_hidden,
                            self.problems.is_some(),
                            self.split
                                .as_ref()
                                .map_or(!self.right_hidden, |s| s.sidebar),
                        ),
                        menu_bar,
                        cx,
                    ))
                }
            })
            .children(self.banner(cx).as_ref().map(banner::render))
            .when(welcome, |el| el.child(welcome::render(self, window, cx)))
            .when(!welcome, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .on_drag_move(cx.listener(|this, event, _, cx| this.drag_panel(event, cx)))
                        // Wherever the button is let go, even over a handle.
                        .when(self.panel_drag.is_some(), |row| {
                            row.capture_any_mouse_up(
                                cx.listener(|this, _, _, cx| this.end_panel_drag(cx)),
                            )
                        })
                        .when(!self.sessions_hidden && has_workspace, |row| {
                            row.child(sessions::render(self, cx))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .flex()
                                .flex_col()
                                .when(!self.problems_view.maximized, |column| {
                                    column.child(
                                        div()
                                            .flex_1()
                                            .min_h(size(coris_workspace::CENTER_MIN_HEIGHT))
                                            .flex()
                                            .flex_col()
                                            .child(self.render_groups(cx)),
                                    )
                                })
                                .children(problems::render(self, cx)),
                        )
                        .when(self.right_shown(cx), |row| {
                            row.child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_shrink_0()
                                    .child(right_sidebar::render(self, cx))
                                    .child(panels::handle(panels::Side::Right, cx))
                                    .children(panels::width_label(self, panels::Side::Right, cx)),
                            )
                        }),
                )
            })
            .map(|el| {
                if welcome {
                    el.child(status_bar::welcome(self.welcome.cloning.clone()))
                } else {
                    el.child(status_bar::render(
                        self.branch_status(cx),
                        self.cursor_position(cx),
                        self.image_status(cx),
                        graph_status,
                        rebase_status,
                        merge_status,
                        pane_branches,
                        settings_status,
                        git_remote,
                        self.waiting_label(cx),
                        lsp_panel::item(self, cx),
                        self.lsp_problem_counts(cx),
                        &self.agents,
                        cx,
                    ))
                }
            })
            .when(self.history.is_some(), |this| {
                this.child(history::backdrop(cx))
            })
            .when(self.agent_usage.is_some(), |this| {
                this.child(agent_usage::backdrop(cx))
            })
            .children(tasks_panel::render_menu(self, cx))
            .children(tests_panel::render_menu(self))
            .children(timeline_panel::render_menu(self, cx))
            .children(problems::render_menu(self, cx))
            .children(self.tab_menu.map(|(tab, at)| {
                let pinned = matches!(tab, CenterTab::File(id)
                    if self.editors.read(cx).doc(id).is_some_and(|d| d.pinned));
                let has_path = self.tab_path(tab, cx).is_some();
                tab_menu::render(tab, at, pinned, has_path, cx)
            }))
            .children(self.render_terminal_tabs_menu(cx))
            .children(self.render_code_actions(window, cx))
            .children(self.render_hints(cx))
            .children(self.render_completions(window, cx))
            .children(self.render_rename(cx))
            .children(self.render_editor_menu())
            .children(self.session_menu.clone().and_then(|(id, at)| {
                let agents = self.agents.read(cx);
                let info = agents.session(&id)?.info.clone();
                let parts = session_menu::parts_items(agents, &id);
                Some(sessions::row_menu(&info, &parts, at, cx))
            }))
            .children(self.picker_overlay(cx))
            .children(self.send_picker_overlay(cx))
            .children(self.theme_picker_overlay(cx))
            .children(self.select_overlay(window, cx))
            .children(self.task_prompt_overlay(cx))
            .children(self.palette_overlay(cx))
            .children(self.lsp_panel_overlay(window, cx))
            .children(self.picture_overlay(window, cx))
            .child(self.toast_layer(window, cx))
    }
}

impl Shell {
    fn save_merge(&mut self, cx: &mut Context<Self>) {
        if let CenterTab::Merge(id) = self.center
            && let Some(merge) = self.merge(id)
        {
            merge.update(cx, |merge, cx| merge.save(cx));
        }
    }

    /// The window's toasts (`013`): bottom right, above the right sidebar's
    /// icon bar, or above the status bar when the sidebar is closed. Drawn
    /// last, above dialogs too, so a toast can be read while one is open.
    fn toast_layer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let mut bottom = theme::STATUS_BAR_HEIGHT + theme::SPACE_12;
        if self.right_shown(cx) {
            bottom += theme::height(theme::SIDEBAR_ICON_BAR_HEIGHT).as_f32();
        }
        gpui_kit::deferred(
            div()
                .absolute()
                .right(size(theme::SPACE_16))
                .bottom(size(bottom))
                .child(toast::stack(window, cx)),
        )
        .with_priority(TOAST_PRIORITY)
    }
}

impl Shell {
    /// The file tabs, in the editors' order.
    pub(crate) fn file_tabs(&self, cx: &App) -> Vec<TabInfo> {
        let editors = self.editors.read(cx);
        let paths: Vec<&Path> = editors.docs().iter().map(|d| d.path.as_path()).collect();
        let labels = editor::tab_labels(&paths);
        editors
            .docs()
            .iter()
            .zip(labels)
            .map(|(doc, label)| TabInfo {
                id: doc.id,
                label,
                modified: editors.is_modified(doc.id),
                pinned: doc.pinned,
                preview: doc.preview_tab,
                change: self.git.read(cx).change_of(&doc.path),
            })
            .collect()
    }

    /// What the center column shows for the open file `id`.
    pub(crate) fn file_view_of(&self, id: DocId, cx: &App) -> Option<FileView> {
        let editors = self.editors.read(cx);
        let doc = editors.doc(id)?;
        let roots: Vec<(&str, &Path)> = self
            .workspace
            .projects
            .iter()
            .map(|p| (p.name.as_str(), p.root.as_path()))
            .collect();
        let hunks = self.agent_hunks(&doc.path, cx);
        editors.set_agent_rows(id, hunks.iter().map(|h| h.hunk.rows.clone()).collect());
        let agent = (self.active_doc() == Some(id))
            .then(|| self.current_agent_hunk(cx).map(|(_, k, n)| (k, n)))
            .flatten();
        Some(FileView {
            id,
            agent,
            crumbs: editor::breadcrumb(&roots, &doc.path),
            preview: editor::has_preview(&doc.path).then_some(doc.preview),
            diagram: coris_project::diagram::is_diagram_file(&doc.path),
            picture: doc.picture.clone(),
            name: doc
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            dir: doc.path.parent().map(Path::to_path_buf).unwrap_or_default(),
            preview_scroll: doc.preview_scroll.clone(),
            state: doc.state.clone(),
            find: doc.find.clone(),
            notice: doc.notice,
            counter: if editors.shows_reference(id) {
                self.references.read(cx).counter(&doc.path)
            } else {
                let count = editors.match_counter(id, cx);
                count.map(|(current, total)| ("Match", current, total))
            },
            blame: self.blame_view(id, cx),
            tests: self.test_marks_of(id, cx),
            line_changes: self.line_changes_of(id),
            blame_reason: self.blame_unavailable(id),
            font_size: editors.font_size(),
            read_only: doc.read_only,
            symbols: self.symbol_chain(id, cx),
            agent_legend: editors.has_agent_lines(id, cx),
            follow: self.follow_bar_of(id, cx),
        })
    }

    /// Whether the right sidebar is drawn: in a split the split decides
    /// (`011`); never on the Settings tab.
    fn right_shown(&self, _: &App) -> bool {
        self.split
            .as_ref()
            .map_or(!self.right_hidden, |s| s.sidebar)
            && self.center != CenterTab::Settings
    }

    /// The width the right sidebar takes, 0 when it is hidden.
    pub(crate) fn right_shown_width(&self, cx: &App) -> f32 {
        if self.right_shown(cx) {
            self.right_width
        } else {
            0.
        }
    }

    /// Hides the right sidebar, as its toggle does.
    pub(crate) fn hide_right_sidebar(&mut self, cx: &mut Context<Self>) {
        if self.right_shown(cx) {
            self.toggle_right_sidebar(cx);
        }
    }

    pub(crate) fn toggle_sessions_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sessions_hidden = !self.sessions_hidden;
        cx.notify();
    }

    /// Hides or shows the right sidebar; in a split, the split's own
    /// sidebar (`011`), which the layout saves.
    pub(crate) fn toggle_right_sidebar(&mut self, cx: &mut Context<Self>) {
        if let Some(split) = &mut self.split {
            split.sidebar = !split.sidebar;
            self.save_layout(cx);
        } else {
            self.right_hidden = !self.right_hidden;
        }
        cx.notify();
    }

    /// Shows `text` as an error toast in this window once the current update
    /// ends, for code that has no `Window` at hand.
    pub(crate) fn error_toast(&self, text: String, cx: &mut Context<Self>) {
        let handle = self.window;
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    toast::show(toast::Toast::error(text), window, cx);
                })
                .ok();
        });
    }

    /// The banner under the title bar, if one is due: a settings file that
    /// does not parse, else something that went wrong at start, which ✕
    /// dismisses.
    fn banner(&self, cx: &Context<Self>) -> Option<banner::Banner> {
        if let Some(error) = self.settings.errors().first() {
            let place = if error.line == 0 {
                error.path.display().to_string()
            } else {
                format!("{}:{}:{}", error.path.display(), error.line, error.column)
            };
            return Some(banner::Banner::warning(
                "banner-settings",
                format!("Settings not applied: {place} {}", error.message),
            ));
        }
        if let Some(error) = self.agents.read(cx).registry_errors.first() {
            return Some(banner::Banner::warning(
                "banner-agents",
                format!("Agent not added: {error}"),
            ));
        }
        if let Some(text) = self.notices.first() {
            let shell = cx.weak_entity();
            return Some(banner::Banner {
                dismiss: Some(Rc::new(move |_, cx| {
                    shell
                        .update(cx, |this, cx| {
                            this.notices.remove(0);
                            cx.notify();
                        })
                        .ok();
                })),
                ..banner::Banner::warning("banner-state", text.clone())
            });
        }
        update_model::UpdateModel::global(cx)?.read(cx).banner()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use gpui_kit::base::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, Pixels, TestAppContext, WindowHandle, px};

    use super::*;

    pub(crate) fn setup(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Fonts::install(cx);
            apply_theme(&Default::default(), cx);
            git_panel::init(cx);
            terminals::init(cx);
            graph_view::init(cx);
            editing::init(cx);
            agent_sessions::init(cx);
            composer::init(cx);
            review_card::init(cx);
            searching::init(cx);
            terminal_find::init(cx);
            split::init(cx);
            settings_view::init(cx);
            palette::init(cx);
            theme_picker::init(cx);
            init_shell_keys(cx);
            menus::init(cx);
            commanding::init(cx);
            edit_commands::init(cx);
            keymap_view::init(cx);
            merge_view::init(cx);
        });
    }

    /// Opens the shell, over no folder, in a headless window of the given size.
    pub(crate) fn open(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
    ) -> (WindowHandle<Root>, Entity<Shell>) {
        // One empty folder: with none, the window shows the welcome screen.
        let folder = std::env::temp_dir().join("coris-ui-test-shell");
        std::fs::create_dir_all(&folder).unwrap();
        let boot = Boot::for_test(Workspace::single(folder), &std::env::temp_dir());
        open_boot(cx, width, height, boot)
    }

    /// Opens the shell over `boot` and lets the first reads finish.
    pub(crate) fn open_boot(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
        boot: Boot,
    ) -> (WindowHandle<Root>, Entity<Shell>) {
        setup(cx);
        cx.update(|cx| {
            if !cx.has_global::<windows::AppState>() {
                cx.set_global(windows::AppState {
                    state: boot.state.clone(),
                    local_history: boot.local_history.clone(),
                    agents_dir: boot.agents_dir.clone(),
                    untitled_dir: boot.untitled_dir.clone(),
                    notices: Default::default(),
                });
            }
            // No automatic check and no real download in a test.
            if crate::update_model::UpdateModel::global(cx).is_none() {
                let dir = tempfile::tempdir().unwrap().keep();
                crate::update_model::UpdateModel::install(
                    boot.state.clone(),
                    coris_workspace::updates::UpdateDir::new(&dir),
                    false,
                    cx,
                );
                let file = boot.settings.user_file().to_path_buf();
                crate::update_model::UpdateModel::global(cx)
                    .unwrap()
                    .update(cx, |m, _| m.settings_file = file);
                crate::adapter_updates::AdapterUpdates::install_global(
                    boot.state.clone(),
                    boot.agents_dir.clone(),
                    false,
                    cx,
                );
            }
        });
        // A terminal's threads wake the window from outside the test's own.
        cx.executor().allow_parking();
        let mut shell = None;
        let mut boot = Some(boot);
        let window = cx.open_window(gpui_kit::size(px(width), px(height)), |window, cx| {
            let boot = boot.take().expect("the window builds once");
            let view = cx.new(|cx| Shell::new(boot, window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        cx.run_until_parked();
        (window, shell.expect("the window ran its builder"))
    }

    /// Opens another window over `workspace`, on the state database of
    /// `first`'s window (`036`).
    pub(crate) fn open_second(
        cx: &mut TestAppContext,
        first: &Entity<Shell>,
        workspace: Workspace,
        user_dir: &Path,
    ) -> (WindowHandle<Root>, Entity<Shell>) {
        let state = cx.update(|cx| first.read(cx).state.clone());
        let boot = Boot::for_test_sharing(workspace, user_dir, state);
        open_boot(cx, 1440., 900., boot)
    }

    /// Delivers a file system event to the shell, as the watcher would.
    pub(crate) fn deliver(
        cx: &mut TestAppContext,
        window: WindowHandle<Root>,
        shell: &Entity<Shell>,
        event: FsEvent,
    ) {
        let shell = shell.clone();
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.on_fs_event(event, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn width(window: &Window, id: &'static str) -> Pixels {
        window.find(id).bounds().size.width
    }

    fn height(window: &Window, id: &'static str) -> Pixels {
        window.find(id).bounds().size.height
    }

    #[gpui_kit::test]
    fn regions_have_the_designed_sizes(cx: &mut TestAppContext) {
        let (window, _) = open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(height(window, "title-bar"), px(theme::TITLE_BAR_HEIGHT));
            assert_eq!(width(window, "sessions"), px(theme::LEFT_SIDEBAR_WIDTH));
            assert_eq!(
                width(window, "right-sidebar"),
                px(theme::RIGHT_SIDEBAR_WIDTH)
            );
            assert_eq!(height(window, "status-bar"), px(theme::STATUS_BAR_HEIGHT));
            assert_eq!(
                width(window, "center"),
                px(theme::WINDOW_WIDTH - theme::LEFT_SIDEBAR_WIDTH - theme::RIGHT_SIDEBAR_WIDTH)
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn the_title_bar_buttons_hide_and_show_the_sidebars(cx: &mut TestAppContext) {
        let (window, _) = open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        let shown = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        for (button, panel) in [
            ("toggle-sessions-sidebar", "sessions"),
            ("toggle-right-sidebar", "right-sidebar"),
        ] {
            assert!(shown(cx, panel));
            cx.update_window(window.into(), |_, window, cx| window.click(button, cx))
                .unwrap();
            assert!(!shown(cx, panel), "{button} hides {panel}");
            cx.update_window(window.into(), |_, window, cx| window.click(button, cx))
                .unwrap();
            assert!(shown(cx, panel), "{button} shows {panel} again");
        }
        // Closed at first: the panel under the center.
        for on in [true, false] {
            cx.update_window(window.into(), |_, window, cx| {
                window.click("toggle-panel", cx)
            })
            .unwrap();
            assert_eq!(shown(cx, "problems"), on);
        }
    }

    #[gpui_kit::test]
    fn sidebars_keep_their_width_in_a_narrower_window(cx: &mut TestAppContext) {
        let (window, _) = open(cx, 1200., 800.);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(width(window, "sessions"), px(theme::LEFT_SIDEBAR_WIDTH));
            assert_eq!(
                width(window, "right-sidebar"),
                px(theme::RIGHT_SIDEBAR_WIDTH)
            );
            assert_eq!(
                width(window, "center"),
                px(1200. - theme::LEFT_SIDEBAR_WIDTH - theme::RIGHT_SIDEBAR_WIDTH)
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn center_tabs_switch_the_center_column(cx: &mut TestAppContext) {
        let o = crate::files::tests::open_proj(cx, |proj| {
            crate::files::tests::write(proj, "main.rs", "fn main() {}\n");
        });
        let (window, shell) = (o.window, o.shell.clone());
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("chat-view").is_some());
            assert!(window.try_find("center-tab-file-1").is_none());

            window.click("center-tab-Terminal", cx);
            assert!(window.try_find("terminal-view").is_some());
            assert!(window.try_find("chat-view").is_none());
        })
        .unwrap();
        let path = o.proj().join("main.rs");
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |s, cx| s.open_file(path, window, cx))
        })
        .unwrap();
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("file-view").is_some());
            assert!(window.try_find("terminal-view").is_none());

            window.click("center-tab-Chat", cx);
            assert!(window.try_find("chat-view").is_some());
            assert!(window.try_find("file-view").is_none());
        })
        .unwrap();
        cx.update(|cx| assert_eq!(shell.read(cx).center, CenterTab::Chat));
    }

    #[gpui_kit::test]
    fn right_tabs_switch_the_right_sidebar(cx: &mut TestAppContext) {
        let (window, shell) = open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("files-view").is_some());

            window.click("right-tab-Changes", cx);
            assert!(window.try_find("changes-view").is_some());
            assert!(window.try_find("files-view").is_none());

            window.click("right-tab-Search", cx);
            assert!(window.try_find("search-view").is_some());
            assert!(window.try_find("changes-view").is_none());

            window.click("right-tab-Files", cx);
            assert!(window.try_find("files-view").is_some());

            // Tasks (`033`) and Timeline (`034`) follow Source Control.
            let xs: Vec<_> = ["right-tab-Changes", "right-tab-Tasks", "right-tab-Timeline"]
                .into_iter()
                .map(|id| window.find(id).bounds().origin.x)
                .collect();
            assert!(xs.is_sorted(), "{xs:?}");
            window.click("right-tab-Timeline", cx);
            assert!(window.try_find("timeline-view").is_some());
            assert!(window.try_find("files-view").is_none());
            window.click("right-tab-Tasks", cx);
            assert!(window.try_find("tasks-view").is_some());
            assert!(window.try_find("files-view").is_none());
        })
        .unwrap();
        cx.update(|cx| assert_eq!(shell.read(cx).right, RightTab::Tasks));
    }
    /// A window's size comes back with its workspace, and the size of the
    /// window closed last with the welcome screen; a placement that no
    /// display holds gives the default size (`044`).
    #[gpui_kit::test]
    fn a_window_opens_where_it_was_closed(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("proj");
        std::fs::create_dir_all(&folder).unwrap();
        let user = dir.path().join("user");
        let boot = Boot::for_test(Workspace::single(folder.clone()), &user);
        let state = boot.state.clone();
        let (window, shell) = open_boot(cx, 1440., 900., boot);

        cx.simulate_window_resize(window.into(), gpui_kit::size(px(1000.), px(700.)));
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            assert!(shell.update(cx, |shell, cx| shell.close_requested(window, cx)));
            window.remove_window();
        })
        .unwrap();
        let key = Workspace::single(folder.clone()).key().unwrap();
        let saved = state.load_layout(&key).unwrap().unwrap().window.unwrap();
        assert_eq!((saved.width, saved.height), (1000., 700.));
        assert_eq!(state.last_window().unwrap(), Some(saved.clone()));

        let sized = |bounds: WindowBounds| {
            let size = bounds.get_bounds().size;
            (size.width.as_f32(), size.height.as_f32())
        };
        let again = Boot::for_test_sharing(Workspace::single(folder.clone()), &user, state.clone());
        let (bounds, display) = cx.update(|cx| new_window_bounds(&again, cx));
        assert_eq!(sized(bounds), (1000., 700.));
        assert!(display.is_some());

        // The welcome screen, with no window open.
        let welcome = Boot::for_test_sharing(Workspace::default(), &user, state.clone());
        let (bounds, _) = cx.update(|cx| new_window_bounds(&welcome, cx));
        assert_eq!(sized(bounds), (1000., 700.));

        // Larger than the display, or on one that is gone.
        let mut layout = state.load_layout(&key).unwrap().unwrap();
        layout.window = Some(WindowPlacement {
            width: 5000.,
            ..saved.clone()
        });
        state.save_layout(&key, &layout).unwrap();
        state
            .save_last_window(&WindowPlacement {
                display: Some("gone".into()),
                ..saved
            })
            .unwrap();
        for boot in [&again, &welcome] {
            let (bounds, _) = cx.update(|cx| new_window_bounds(boot, cx));
            assert_eq!(sized(bounds), (theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT));
        }
    }

    #[gpui_kit::test]
    fn start_notices_are_dismissed_one_at_a_time(cx: &mut TestAppContext) {
        let folder = std::env::temp_dir().join("coris-ui-test-shell");
        std::fs::create_dir_all(&folder).unwrap();
        let mut boot = Boot::for_test(Workspace::single(folder), &std::env::temp_dir());
        boot.notices = vec!["first".into(), "second".into()];
        let (window, shell) = open_boot(cx, 1440., 900., boot);
        let notices = |cx: &mut TestAppContext| cx.update(|cx| shell.read(cx).notices.clone());
        let shown = |cx: &mut TestAppContext| {
            git_panel::tests::with(cx, window, |window, _| {
                window.try_find("banner-state").is_some()
            })
        };
        assert!(shown(cx));
        git_panel::tests::click(cx, window, "banner-state-dismiss");
        assert_eq!(notices(cx), ["second"]);
        assert!(shown(cx));
        git_panel::tests::click(cx, window, "banner-state-dismiss");
        assert!(notices(cx).is_empty());
        assert!(!shown(cx));
    }

    #[gpui_kit::test]
    fn a_later_failure_shows_in_a_toast_not_the_banner(cx: &mut TestAppContext) {
        let (window, shell) = open(cx, 1440., 900.);
        cx.update(|cx| {
            shell.update(cx, |s, cx| {
                s.error_toast("Keymap not saved: denied".into(), cx)
            })
        });
        cx.run_until_parked();
        let toasts = git_panel::tests::with(cx, window, |window, cx| toast::texts(window, cx));
        assert_eq!(toasts, ["Keymap not saved: denied"]);
        assert!(cx.update(|cx| shell.read(cx).notices.is_empty()));
    }
}
