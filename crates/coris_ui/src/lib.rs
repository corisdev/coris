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

mod assets;
mod banner;
mod chat;
mod composer;
mod dialog;
mod files;
mod git_panel;
mod git_refs;
mod right_sidebar;
mod sample;
mod sample_repo;
mod sessions;
mod startup;
mod status_bar;
mod theme;
mod title_bar;
mod widgets;
mod workspace_actions;
mod workspace_menu;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use coris_project::{FsEvent, Watcher};
use coris_settings::SettingsStore;
use coris_workspace::{StateStore, Workspace};
use futures::StreamExt as _;

use gpui_kit::component::input::InputState;
use gpui_kit::component::{Theme, ThemeMode, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, Image, ImageFormat, IntoElement,
    ParentElement as _, Render, Styled as _, TaskExt as _, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, point,
};

use crate::files::{FilesEvent, FilesPanel, SharedWatcher};
use crate::git_panel::GitPanel;
use crate::startup::Boot;
use crate::theme::{color, size};
use crate::widgets::Fonts;

pub const APP_NAME: &str = "Coris";

/// Tabs of the center column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterTab {
    Chat,
    Terminal,
    /// The file open in the editor.
    File,
}

/// Tabs of the right sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightTab {
    Files,
    Changes,
    Search,
}

/// Starts the application and blocks until it quits. `path` is a folder or a
/// workspace file to open.
pub fn run(path: Option<PathBuf>) {
    gpui_kit::application()
        .with_assets(assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            Fonts::install(cx);
            apply_theme(cx);
            git_panel::init(cx);
            open_main_window(Boot::open(path), cx);
        });
}

/// Points the component library's theme at the design tokens, so the parts
/// it draws (the composer's input) match the rest of the window.
fn apply_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let fonts = cx.global::<Fonts>().clone();
    Theme::update(cx, |t| {
        t.font_family = fonts.ui;
        t.mono_font_family = fonts.mono;
        t.font_size = size(theme::TEXT_BASE);
        t.background = color(theme::BACKGROUND).into();
        t.foreground = color(theme::FOREGROUND_BRIGHT).into();
        t.muted_foreground = color(theme::SUBTLE).into();
        t.border = color(theme::BORDER_STRONG).into();
        t.caret = color(theme::PRIMARY).into();
        t.selection = color(theme::SELECTED).into();
        t.title_bar = color(theme::PANEL).into();
        t.title_bar_border = color(theme::BORDER).into();
    });
}

fn open_main_window(boot: Boot, cx: &mut App) {
    let bounds = Bounds::centered(
        None,
        gpui_kit::size(size(theme::WINDOW_WIDTH), size(theme::WINDOW_HEIGHT)),
        cx,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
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
    .detach_and_log_err(cx);
}

/// Root view of a workspace window.
pub struct Shell {
    center: CenterTab,
    right: RightTab,
    composer: Entity<InputState>,
    git: Entity<GitPanel>,
    files: Entity<FilesPanel>,
    mark: Arc<Image>,
    workspace: Workspace,
    settings: SettingsStore,
    state: StateStore,
    watcher: Option<SharedWatcher>,
    /// Directories watched for changes to settings files.
    settings_watched: BTreeSet<PathBuf>,
    notices: Vec<String>,
    menu_open: bool,
}

impl Shell {
    fn new(boot: Boot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let agent = sample::selected_session().agent;
        let watcher = boot.watch.then(|| Self::watch(cx)).flatten();
        let files =
            cx.new(|cx| FilesPanel::new(&boot.workspace, &boot.settings, watcher.clone(), cx));
        cx.subscribe_in(
            &files,
            window,
            |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::AddFolder => this.pick_folder_to_add(window, cx),
                FilesEvent::Changed => this.save_layout(cx),
            },
        )
        .detach();
        let mut shell = Self {
            center: CenterTab::Chat,
            right: RightTab::Files,
            composer: cx.new(|cx| InputState::new(window, cx).placeholder(format!("Ask {agent}"))),
            git: cx.new(|cx| GitPanel::sample(window, cx)),
            files,
            mark: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                assets::MARK_SVG.to_vec(),
            )),
            workspace: boot.workspace,
            settings: boot.settings,
            state: boot.state,
            watcher,
            settings_watched: BTreeSet::new(),
            notices: boot.notices,
            menu_open: false,
        };
        shell.sync_settings_watches();
        shell.apply_saved_layout(cx);
        shell
    }

    /// Starts the file watcher; its events arrive in [`Shell::on_fs_event`].
    fn watch(cx: &mut Context<Self>) -> Option<SharedWatcher> {
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let watcher = Watcher::new(move |event| {
            let _ = tx.unbounded_send(event);
        })
        .ok()?;
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                if this
                    .update(cx, |this, cx| this.on_fs_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(Rc::new(RefCell::new(watcher)))
    }

    pub(crate) fn on_fs_event(&mut self, event: FsEvent, cx: &mut Context<Self>) {
        self.reload_settings_in(&event, cx);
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
        self.center = tab;
        cx.notify();
    }

    pub(crate) fn select_right(&mut self, tab: RightTab, cx: &mut Context<Self>) {
        self.right = tab;
        self.save_layout(cx);
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fonts = cx.global::<Fonts>().clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .relative()
            .bg(color(theme::BACKGROUND))
            .text_color(color(theme::FOREGROUND))
            .font_family(fonts.ui)
            .text_size(size(theme::TEXT_BASE))
            .child(title_bar::render(&self.mark, &self.workspace, cx))
            .children(self.banner().as_ref().map(banner::render))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(sessions::render(cx))
                    .child(chat::render(self.center, &self.composer, cx))
                    .child(right_sidebar::render(
                        self.right,
                        &self.git,
                        &self.files,
                        cx,
                    )),
            )
            .child(status_bar::render(cx))
            .when(self.menu_open, |this| {
                let names = self.menu_names();
                this.child(workspace_menu::render(&self.workspace, &names, cx))
            })
    }
}

impl Shell {
    /// The banner under the title bar, if one is due: a settings file that
    /// does not parse, else something that went wrong at start.
    fn banner(&self) -> Option<banner::Banner> {
        if let Some(error) = self.settings.errors().first() {
            let place = if error.line == 0 {
                error.path.display().to_string()
            } else {
                format!("{}:{}:{}", error.path.display(), error.line, error.column)
            };
            return Some(banner::Banner {
                id: "banner-settings",
                text: format!("Settings not applied: {place} {}", error.message),
            });
        }
        self.notices.first().map(|text| banner::Banner {
            id: "banner-state",
            text: text.clone(),
        })
    }

    /// Folder names as Files shows them, for the menu's Remove items.
    fn menu_names(&self) -> Vec<String> {
        crate::git_panel::unique_names(self.workspace.projects.iter().map(|p| p.name.as_str()))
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
            apply_theme(cx);
            git_panel::init(cx);
        });
    }

    /// Opens the shell, over no folder, in a headless window of the given size.
    pub(crate) fn open(
        cx: &mut TestAppContext,
        width: f32,
        height: f32,
    ) -> (WindowHandle<Root>, Entity<Shell>) {
        let boot = Boot::for_test(Workspace::default(), &std::env::temp_dir());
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
        let (window, shell) = open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("chat-view").is_some());

            window.click("center-tab-Terminal", cx);
            assert!(window.try_find("terminal-view").is_some());
            assert!(window.try_find("chat-view").is_none());

            window.click("center-tab-File", cx);
            assert!(window.try_find("file-view").is_some());
            assert!(window.try_find("terminal-view").is_none());

            window.click("center-tab-Chat", cx);
            assert!(window.try_find("chat-view").is_some());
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
        })
        .unwrap();
        cx.update(|cx| assert_eq!(shell.read(cx).right, RightTab::Files));
    }

    #[gpui_kit::test]
    fn show_changes_opens_the_changes_tab(cx: &mut TestAppContext) {
        let (window, _) = open(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT);
        cx.update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("show-changes", cx);
            assert!(window.try_find("changes-view").is_some());
        })
        .unwrap();
    }
}
