//! The welcome screen (`specs/009-welcome`): shown in place of the sidebars
//! and the center while no workspace is open. It reads the recent list and
//! the agent registry; opening goes through the shell's own paths, which run
//! nothing from the folder (FR-007).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, FontWeight, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, img,
};

use crate::settings_view::short_path;
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip, dot};
use crate::{CenterTab, Shell, sample};

/// The two-tone Coris mark for dark surfaces, from `assets/brand/`.
const MARK_SVG: &[u8] = include_bytes!("../../../assets/brand/coris-mark.svg");

/// The recent workspaces the list reads: as many as File › Open Recent.
const RECENT_LIMIT: usize = 10;

/// What the welcome screen keeps between frames.
pub struct Welcome {
    /// The agent whose install guide the column shows (R7).
    pub guide: Option<String>,
    /// The repository being cloned, by name (R6).
    pub cloning: Option<SharedString>,
    /// Rows from `sample.rs` instead of the stores: window tests and the
    /// visual check (R9).
    pub sample: bool,
    mark: Arc<Image>,
}

impl Default for Welcome {
    fn default() -> Self {
        Self {
            guide: None,
            cloning: None,
            sample: false,
            // The circles are filled with the surface under them, as the
            // design draws the lockup on the window background.
            mark: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                String::from_utf8_lossy(MARK_SVG)
                    .replace(
                        &format!("#{:06x}", theme::PANEL),
                        &format!("#{:06x}", theme::BACKGROUND),
                    )
                    .into_bytes(),
            )),
        }
    }
}

/// A row of the RECENT card.
#[derive(Debug, Clone, PartialEq)]
pub struct WelcomeRecent {
    pub path: PathBuf,
    pub name: SharedString,
    /// "~/code/x · 3 folders".
    pub detail: SharedString,
    /// Sessions running in the window that shows it (`036` FR-013).
    pub running: u32,
}

/// A row of the AGENTS ON THIS COMPUTER card.
#[derive(Debug, Clone, PartialEq)]
pub struct WelcomeAgent {
    pub id: String,
    pub name: SharedString,
    pub command: SharedString,
    pub found: bool,
    /// Coris has an install guide for it.
    pub guide: bool,
}

/// " · 1 folder" or " · N folders" after the path.
fn detail(path: &str, folders: u32) -> SharedString {
    let unit = if folders == 1 { "folder" } else { "folders" };
    format!("{path} \u{b7} {folders} {unit}").into()
}

/// How many rows of `row` fit in `available` once `fixed` is taken: at least
/// one, at most `len` (R5).
pub(crate) fn fit_rows(available: f32, fixed: f32, row: f32, len: usize) -> usize {
    let room = ((available - fixed) / row).floor().max(1.) as usize;
    room.min(len)
}

/// The column's height without the recent rows: padding, lockup, title,
/// buttons, the RECENT label and card border, the agents block, the gaps.
fn fixed_height(agents: usize) -> f32 {
    let line = |height, token| theme::line(height, token).as_f32();
    let label = line(theme::WELCOME_LABEL_HEIGHT, theme::TEXT_XS) + theme::WELCOME_LABEL_GAP;
    let title = line(theme::WELCOME_TITLE_LINE, theme::TEXT_WELCOME_TITLE)
        + theme::WELCOME_TITLE_GAP
        + line(theme::WELCOME_LINE_HEIGHT, theme::TEXT_MESSAGE);
    let agents_block = label
        + agents as f32 * theme::WELCOME_AGENT_ROW
        + 2.
        + theme::WELCOME_NOTE_GAP
        + line(theme::WELCOME_NOTE_LINE, theme::TEXT_SM);
    2. * theme::WELCOME_PAD_Y
        + theme::WELCOME_MARK_SIZE
        + title
        + theme::WELCOME_BUTTON_HEIGHT
        + label
        + 2.
        + agents_block
        + 4. * theme::WELCOME_GAP
}

impl Shell {
    /// No workspace is open and Settings is not shown: the body is the
    /// welcome screen (R2).
    pub(crate) fn shows_welcome(&self) -> bool {
        self.workspace.projects.is_empty() && self.center != CenterTab::Settings
    }

    /// The recent workspaces, newest first.
    fn welcome_recent(&self, cx: &App) -> Vec<WelcomeRecent> {
        if self.welcome.sample {
            return sample::WELCOME_RECENT
                .iter()
                .map(|r| WelcomeRecent {
                    path: PathBuf::from(r.path),
                    name: r.name.into(),
                    detail: detail(r.path, r.folders),
                    running: r.running,
                })
                .collect();
        }
        self.state
            .recent(RECENT_LIMIT)
            .unwrap_or_default()
            .into_iter()
            .map(|r| WelcomeRecent {
                detail: detail(&short_path(&r.path), r.folder_count),
                name: r.name.into(),
                path: r.path,
                // Sessions run in the window showing it, if any (`036` FR-013).
                running: crate::windows::Windows::running(&r.key, cx),
            })
            .collect()
    }

    /// The agents the registry knows, found or not (R8).
    fn welcome_agents(&self, cx: &Context<Self>) -> Vec<WelcomeAgent> {
        if self.welcome.sample {
            return sample::WELCOME_AGENTS
                .iter()
                .map(|a| WelcomeAgent {
                    id: a.id.into(),
                    name: a.name.into(),
                    command: a.command.into(),
                    found: a.found,
                    guide: !a.found,
                })
                .collect();
        }
        self.agents
            .read(cx)
            .registry()
            .entries()
            .iter()
            .map(|entry| {
                let def = &entry.definition;
                let command = def
                    .cli
                    .as_ref()
                    .or(def.acp.as_ref())
                    .map(|c| c.program.clone())
                    .unwrap_or_default();
                WelcomeAgent {
                    id: def.id.clone(),
                    name: def.name.clone().into(),
                    command: command.into(),
                    found: entry.is_found(),
                    guide: coris_agent::install_guide(&def.id).is_some(),
                }
            })
            .collect()
    }

    fn show_guide(&mut self, id: String, cx: &mut Context<Self>) {
        self.welcome.guide = Some(id);
        cx.notify();
    }

    /// Back from a guide: the agents are looked up again, so one installed
    /// meanwhile reads Found (file checks only).
    fn close_guide(&mut self, cx: &mut Context<Self>) {
        self.welcome.guide = None;
        self.agents
            .update(cx, |agents, _| agents.rebuild_registry());
        cx.notify();
    }
}

/// The body of the window while [`Shell::shows_welcome`].
pub fn render(shell: &Shell, window: &Window, cx: &mut Context<Shell>) -> AnyElement {
    let fonts = cx.global::<Fonts>().clone();
    let column = div()
        .id("welcome")
        .w_full()
        .max_w(size(theme::WELCOME_MAX_WIDTH))
        .h_full()
        .px(size(theme::WELCOME_PAD_X))
        .py(size(theme::WELCOME_PAD_Y))
        .flex()
        .flex_col()
        .gap(size(theme::WELCOME_GAP));
    let column = match shell.welcome.guide.clone() {
        Some(id) => column.child(guide_page(&id, cx)),
        None => {
            let agents = shell.welcome_agents(cx);
            let mut recent = shell.welcome_recent(cx);
            let available = f32::from(window.viewport_size().height)
                - theme::TITLE_BAR_HEIGHT
                - theme::STATUS_BAR_HEIGHT;
            let shown = fit_rows(
                available,
                fixed_height(agents.len()),
                theme::room_for_two(theme::WELCOME_RECENT_ROW).as_f32(),
                recent.len(),
            );
            recent.truncate(shown);
            column
                .child(lockup(&shell.welcome.mark, &fonts.mono))
                .child(title())
                .child(actions(shell.welcome.cloning.is_some(), cx))
                .when(!recent.is_empty(), |c| {
                    c.child(recent_card(recent, &fonts.mono, cx))
                })
                .child(agents_card(agents, &fonts.mono, cx))
        }
    };
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .justify_center()
        .overflow_hidden()
        .child(column.test_support())
        .into_any_element()
}

fn lockup(mark: &Arc<Image>, mono: &SharedString) -> impl IntoElement {
    div()
        .id("welcome-lockup")
        .flex()
        .items_center()
        .gap(size(theme::SPACE_10))
        .child(img(mark.clone()).size(size(theme::WELCOME_MARK_SIZE)))
        .child(
            div()
                .font_family(mono.clone())
                .text_size(theme::code(theme::TEXT_WELCOME_LOCKUP))
                .line_height(theme::code(theme::TEXT_WELCOME_LOCKUP))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("coris"),
        )
        .test_support()
}

fn title() -> impl IntoElement {
    div()
        .id("welcome-title")
        .flex()
        .flex_col()
        .gap(size(theme::WELCOME_TITLE_GAP))
        .child(
            div()
                .text_size(theme::text(theme::TEXT_WELCOME_TITLE))
                .line_height(theme::line(
                    theme::WELCOME_TITLE_LINE,
                    theme::TEXT_WELCOME_TITLE,
                ))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color(theme::FOREGROUND_BRIGHT))
                .child("Open a workspace"),
        )
        .child(
            div()
                .text_size(theme::text(theme::TEXT_MESSAGE))
                .line_height(theme::line(theme::WELCOME_LINE_HEIGHT, theme::TEXT_MESSAGE))
                .text_color(color(theme::MUTED))
                .child(
                    "A workspace is one or more folders. Agents, files and git all work inside it.",
                ),
        )
        .test_support()
}

/// A 36-high button as the design's `.btn`; `primary` fills it.
fn button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    enabled: bool,
    cx: &mut Context<Shell>,
    press: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) -> AnyElement {
    let (bg, border, fg) = if primary {
        (
            theme::fill(theme::PRIMARY),
            theme::fill(theme::PRIMARY),
            theme::ON_FILL,
        )
    } else {
        (
            theme::ELEVATED,
            theme::BORDER_STRONG,
            theme::FOREGROUND_BRIGHT,
        )
    };
    div()
        .id(id)
        .h(size(theme::WELCOME_BUTTON_HEIGHT))
        .px(size(theme::SPACE_12))
        .flex()
        .items_center()
        .rounded(size(theme::RADIUS_BUTTON))
        .bg(color(bg))
        .border_1()
        .border_color(color(border))
        .text_size(theme::text(theme::TEXT_SM))
        .font_weight(FontWeight::MEDIUM)
        .text_color(color(fg))
        .whitespace_nowrap()
        .aria_label(label)
        .child(label)
        .when(enabled, |b| {
            b.cursor_pointer()
                .when(!primary, |b| b.hover(|s| s.bg(color(theme::SELECTED))))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| press(this, window, cx)),
                )
        })
        .when(!enabled, |b| b.opacity(theme::NAV_DISABLED_OPACITY))
        .test_support()
        .into_any_element()
}

fn actions(cloning: bool, cx: &mut Context<Shell>) -> impl IntoElement {
    div()
        .flex()
        .flex_wrap()
        .gap(size(theme::SPACE_10))
        .child(button(
            "welcome-open-folder",
            "Open folder",
            true,
            true,
            cx,
            |this, window, cx| this.open_folder_dialog(window, cx),
        ))
        .child(button(
            "welcome-open-workspace",
            "Open workspace file",
            false,
            true,
            cx,
            |this, window, cx| this.open_workspace_dialog(window, cx),
        ))
        .child(button(
            "welcome-clone",
            "Clone repository",
            false,
            !cloning,
            cx,
            |this, window, cx| this.open_palette_clone(window, cx),
        ))
}

/// RECENT, AGENTS ON THIS COMPUTER: 11 px, semibold, muted, 8 above the card.
fn label(text: &'static str) -> impl IntoElement {
    div()
        .h(theme::line(theme::WELCOME_LABEL_HEIGHT, theme::TEXT_XS))
        .mb(size(theme::WELCOME_LABEL_GAP))
        .text_size(theme::text(theme::TEXT_XS))
        .line_height(theme::line(theme::WELCOME_LABEL_HEIGHT, theme::TEXT_XS))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color(theme::MUTED))
        .child(text)
}

fn card() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .rounded(size(theme::RADIUS_CARD))
        .overflow_hidden()
        .bg(color(theme::PANEL))
}

fn recent_card(
    rows: Vec<WelcomeRecent>,
    mono: &SharedString,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(n, row)| {
        let path = row.path.clone();
        div()
            .id(SharedString::from(format!("welcome-recent-{n}")))
            .h(theme::room_for_two(theme::WELCOME_RECENT_ROW))
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .when(n < last, |r| {
                r.border_b_1().border_color(color(theme::BORDER))
            })
            .cursor_pointer()
            .hover(|s| s.bg(color(theme::ELEVATED)))
            .aria_label(row.name.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.open_path_or_notify(&path, window, cx)
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(size(theme::SPACE_2))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(row.name),
                    )
                    .child(
                        div()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_SM))
                            .text_color(color(theme::MUTED))
                            .child(row.detail),
                    ),
            )
            .when(row.running > 0, |r| {
                let text = if row.running == 1 {
                    "1 agent running".to_owned()
                } else {
                    format!("{} agents running", row.running)
                };
                r.child(
                    chip()
                        .id(SharedString::from(format!("welcome-recent-{n}-running")))
                        .aria_label(text.clone())
                        .child(dot(theme::AGENT, theme::SPACE_7))
                        .child(text)
                        .test_support(),
                )
            })
            .test_support()
    });
    div()
        .id("welcome-recent")
        .child(label("RECENT"))
        .child(card().children(rows))
        .test_support()
}

fn agents_card(
    rows: Vec<WelcomeAgent>,
    mono: &SharedString,
    cx: &mut Context<Shell>,
) -> impl IntoElement {
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(n, agent)| {
        let row_id = format!("welcome-agent-{}", agent.id);
        let (state, state_color) = if agent.found {
            ("Found", theme::SUCCESS)
        } else {
            ("Not found", theme::MUTED)
        };
        let guide = (!agent.found && agent.guide).then(|| {
            let id = agent.id.clone();
            div()
                .id(SharedString::from(format!("{row_id}-guide")))
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .hover(|s| s.text_color(color(theme::LINK_HOVER)))
                .aria_label("Install guide")
                .child("Install guide")
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.show_guide(id.clone(), cx)),
                )
                .test_support()
        });
        div()
            .id(SharedString::from(row_id))
            .h(size(theme::WELCOME_AGENT_ROW))
            .px(size(theme::SPACE_14))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_10))
            .when(n < last, |r| {
                r.border_b_1().border_color(color(theme::BORDER))
            })
            .aria_label(format!("{} {state}", agent.name))
            .child(
                div()
                    .w(size(theme::WELCOME_AGENT_NAME_WIDTH))
                    .flex_shrink_0()
                    .truncate()
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child(agent.name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(mono.clone())
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(agent.command),
            )
            .child(div().text_color(color(state_color)).child(state))
            .children(guide)
            .test_support()
    });
    div()
        .id("welcome-agents")
        .child(label("AGENTS ON THIS COMPUTER"))
        .child(card().children(rows))
        .child(
            div()
                .id("welcome-agents-note")
                .mt(size(theme::WELCOME_NOTE_GAP))
                .text_size(theme::text(theme::TEXT_SM))
                .line_height(theme::line(theme::WELCOME_NOTE_LINE, theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child("Each agent signs in through its own CLI. Coris stores no API keys.")
                .test_support(),
        )
        .test_support()
}

/// An agent's install guide in the column, with a way back (R7). Links to
/// the web open in the browser; others are ignored.
fn guide_page(id: &str, cx: &mut Context<Shell>) -> impl IntoElement {
    let text = coris_agent::install_guide(id).unwrap_or("No install guide for this agent.");
    div()
        .id("welcome-guide")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(size(theme::SPACE_16))
        .child(
            div()
                .id("welcome-guide-back")
                .cursor_pointer()
                .text_color(color(theme::PRIMARY))
                .hover(|s| s.text_color(color(theme::LINK_HOVER)))
                .aria_label("Back")
                .child("\u{2190} Back")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_guide(cx)))
                .test_support(),
        )
        .child(
            div()
                .id("welcome-guide-text")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .text_size(theme::text(theme::TEXT_MESSAGE))
                .line_height(theme::line(theme::LINE_HEIGHT_MESSAGE, theme::TEXT_MESSAGE))
                .child(
                    gpui_kit::component::text::TextView::markdown(
                        SharedString::from(format!("welcome-guide-{id}")),
                        text,
                    )
                    .selectable(true)
                    .on_link_click(|url, _, _, cx| {
                        if url.starts_with("https://") || url.starts_with("http://") {
                            cx.open_url(url);
                        }
                    }),
                ),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use coris_workspace::Workspace;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Entity, TestAppContext, WindowHandle};

    use super::*;
    use crate::git_panel::tests::{click, label, present, with};
    use crate::startup::{Boot, touch_recent};
    use crate::tests::open_boot;

    struct Opened {
        window: WindowHandle<gpui_kit::base::Root>,
        shell: Entity<Shell>,
        dir: tempfile::TempDir,
    }

    /// No workspace; `recent` folders (created under the temp dir) on the
    /// list, oldest first.
    fn open_empty(cx: &mut TestAppContext, recent: &[&str]) -> Opened {
        let dir = tempfile::tempdir().unwrap();
        let boot = Boot::for_test(Workspace::default(), &dir.path().join("user"));
        for name in recent {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            touch_recent(&boot.state, &Workspace::single(folder)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (window, shell) = open_boot(cx, theme::WINDOW_WIDTH, theme::WINDOW_HEIGHT, boot);
        Opened { window, shell, dir }
    }

    fn update(
        cx: &mut TestAppContext,
        o: &Opened,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>),
    ) {
        let shell = o.shell.clone();
        with(cx, o.window, move |window, cx| {
            shell.update(cx, |s, cx| f(s, window, cx))
        });
        cx.run_until_parked();
    }

    fn roots(cx: &mut TestAppContext, o: &Opened) -> Vec<PathBuf> {
        cx.update(|cx| {
            o.shell
                .read(cx)
                .workspace
                .projects
                .iter()
                .map(|p| p.root.clone())
                .collect()
        })
    }

    #[gpui_kit::test]
    fn an_empty_window_shows_the_welcome_screen_only(cx: &mut TestAppContext) {
        let o = open_empty(cx, &[]);
        for id in [
            "welcome",
            "welcome-lockup",
            "welcome-title",
            "welcome-open-folder",
            "welcome-open-workspace",
            "welcome-clone",
            "welcome-agents",
            "welcome-agents-note",
        ] {
            assert!(present(cx, o.window, id), "{id}");
        }
        for id in [
            "sessions",
            "right-sidebar",
            "center",
            "nav-back",
            "toggle-sessions-sidebar",
        ] {
            assert!(!present(cx, o.window, id), "{id}");
        }
        assert!(
            !present(cx, o.window, "welcome-recent"),
            "no recents, no list"
        );
        assert_eq!(label(cx, o.window, "command-center"), "No workspace open");
        assert_eq!(label(cx, o.window, "status-welcome"), "Ready");
        let (column, button) = with(cx, o.window, |w, _| {
            (
                w.find("welcome").bounds().size.width,
                w.find("welcome-open-folder").bounds().size.height,
            )
        });
        assert_eq!(column, gpui_kit::px(theme::WELCOME_MAX_WIDTH));
        assert_eq!(button, gpui_kit::px(theme::WELCOME_BUTTON_HEIGHT));
        let new_session = with(cx, o.window, |w, cx| {
            w.is_action_available(&crate::agent_sessions::NewSession, cx)
        });
        assert!(!new_session, "New Session needs a workspace");
    }

    #[gpui_kit::test]
    fn settings_shows_over_the_welcome_screen_and_closing_it_returns(cx: &mut TestAppContext) {
        let o = open_empty(cx, &[]);
        update(cx, &o, |s, _, cx| s.open_settings(cx));
        assert!(!present(cx, o.window, "welcome"));
        update(cx, &o, |s, _, cx| s.close_settings(cx));
        assert!(present(cx, o.window, "welcome"));
    }

    #[gpui_kit::test]
    fn a_workspace_never_shows_the_welcome_screen(cx: &mut TestAppContext) {
        let o = crate::files::tests::open_proj(cx, |_| {});
        assert!(!present(cx, o.window, "welcome"));
        assert!(present(cx, o.window, "sessions"));
    }

    #[gpui_kit::test]
    fn recents_list_newest_first_and_a_click_opens_one(cx: &mut TestAppContext) {
        let o = open_empty(cx, &["older", "newer"]);
        assert_eq!(label(cx, o.window, "welcome-recent-0"), "newer");
        assert_eq!(label(cx, o.window, "welcome-recent-1"), "older");
        assert!(!present(cx, o.window, "welcome-recent-0-running"));
        let height = with(cx, o.window, |w, _| {
            w.find("welcome-recent-0").bounds().size.height
        });
        assert_eq!(height, gpui_kit::px(theme::WELCOME_RECENT_ROW));

        click(cx, o.window, "welcome-recent-1");
        let older = std::fs::canonicalize(o.dir.path().join("older")).unwrap();
        assert_eq!(roots(cx, &o), vec![older]);
        assert!(!present(cx, o.window, "welcome"));
        assert!(present(cx, o.window, "sessions"));
    }

    #[gpui_kit::test]
    fn a_missing_recent_warns_and_the_welcome_screen_stays(cx: &mut TestAppContext) {
        let o = open_empty(cx, &["gone"]);
        std::fs::remove_dir(o.dir.path().join("gone")).unwrap();
        click(cx, o.window, "welcome-recent-0");
        assert!(roots(cx, &o).is_empty());
        assert!(present(cx, o.window, "welcome"));
        assert!(
            present(cx, o.window, "welcome-recent-0"),
            "the entry is kept"
        );
    }

    #[gpui_kit::test]
    fn the_sample_rows_match_the_design(cx: &mut TestAppContext) {
        let o = open_empty(cx, &[]);
        update(cx, &o, |s, _, cx| {
            s.welcome.sample = true;
            cx.notify();
        });
        assert_eq!(
            label(cx, o.window, "welcome-recent-0-running"),
            "2 agents running"
        );
        assert!(!present(cx, o.window, "welcome-recent-1-running"));
        assert!(
            !present(cx, o.window, "welcome-agent-claude-code-guide"),
            "found: no link"
        );
        assert!(present(cx, o.window, "welcome-agent-gemini-guide"));
        let row = with(cx, o.window, |w, _| {
            w.find("welcome-agent-codex").bounds().size.height
        });
        assert_eq!(row, gpui_kit::px(theme::WELCOME_AGENT_ROW));
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn agents_read_found_from_path_and_a_guide_shows_and_goes_back(cx: &mut TestAppContext) {
        use std::os::unix::fs::PermissionsExt as _;

        // Tests look agents up on an empty PATH: nothing is found.
        let o = open_empty(cx, &[]);
        assert_eq!(
            label(cx, o.window, "welcome-agent-claude-code"),
            "Claude Code Not found"
        );
        assert!(present(cx, o.window, "welcome-agent-codex-guide"));

        click(cx, o.window, "welcome-agent-codex-guide");
        assert!(present(cx, o.window, "welcome-guide"));
        assert!(!present(cx, o.window, "welcome-agents"));

        // `claude` appears on PATH meanwhile.
        let bin = o.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let claude = bin.join("claude");
        std::fs::write(&claude, "#!/bin/sh\nexit 1\n").unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.agents.update(cx, |a, _| {
                    a.set_env(vec![("PATH".into(), bin.clone().into())])
                })
            })
        });
        click(cx, o.window, "welcome-guide-back");
        assert!(present(cx, o.window, "welcome-agents"));
        assert_eq!(
            label(cx, o.window, "welcome-agent-claude-code"),
            "Claude Code Found"
        );
        assert!(!present(cx, o.window, "welcome-agent-claude-code-guide"));
    }

    #[gpui_kit::test]
    fn an_agent_the_user_added_has_no_guide_and_nothing_is_started(cx: &mut TestAppContext) {
        let o = open_empty(cx, &[]);
        let mine = coris_settings::AgentSettings {
            name: "Mine".into(),
            acp: None,
            cli: Some(coris_settings::CommandSettings {
                program: "mine".into(),
                args: Vec::new(),
                resume: None,
            }),
            env: Default::default(),
        };
        cx.update(|cx| {
            o.shell.update(cx, |s, cx| {
                s.agents.update(cx, |a, _| {
                    a.set_user_agents([("mine".to_owned(), mine)].into_iter().collect())
                })
            })
        });
        with(cx, o.window, |w, _| w.refresh());
        assert_eq!(label(cx, o.window, "welcome-agent-mine"), "Mine Not found");
        assert!(!present(cx, o.window, "welcome-agent-mine-guide"));
        // Detection only looks commands up: no agent process (SC-004).
        cx.update(|cx| assert!(o.shell.read(cx).agents.read(cx).processes.is_empty()));
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "git {args:?}");
    }

    fn type_url(cx: &mut TestAppContext, o: &Opened, text: &str) {
        let palette = cx.update(|cx| {
            o.shell
                .read(cx)
                .palette
                .clone()
                .expect("the palette is open")
        });
        let text = text.to_owned();
        with(cx, o.window, move |w, cx| {
            palette.update(cx, |p, cx| {
                p.query.update(cx, |q, cx| q.set_value(text, w, cx))
            })
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn clone_asks_for_a_url_then_a_folder_and_opens_the_clone(cx: &mut TestAppContext) {
        let o = open_empty(cx, &[]);
        let source = o.dir.path().join("src").join("shop");
        std::fs::create_dir_all(&source).unwrap();
        git(&source, &["init", "-q"]);
        std::fs::write(source.join("a.txt"), "a\n").unwrap();
        git(&source, &["add", "a.txt"]);
        git(&source, &["commit", "-q", "-m", "one"]);
        let parent = o.dir.path().join("clones");
        std::fs::create_dir_all(&parent).unwrap();

        click(cx, o.window, "welcome-clone");
        assert!(present(cx, o.window, "quick-pick"));
        assert!(present(cx, o.window, "palette-clone-hint"));
        assert!(!present(cx, o.window, "palette-clone-url"));
        type_url(cx, &o, "-x");
        assert!(!present(cx, o.window, "palette-clone-url"), "not a URL");
        type_url(cx, &o, source.to_str().unwrap());
        assert!(present(cx, o.window, "palette-clone-url"));

        cx.simulate_keystrokes(o.window.into(), "enter");
        cx.run_until_parked();
        assert!(!present(cx, o.window, "quick-pick"));
        assert!(cx.did_prompt_for_paths());
        cx.simulate_path_prompt_response({
            let parent = parent.clone();
            move |options| {
                assert!(options.directories && !options.files);
                Some(vec![parent])
            }
        });
        cx.run_until_parked();
        let clone = std::fs::canonicalize(parent.join("shop")).unwrap();
        assert_eq!(roots(cx, &o), vec![clone.clone()]);
        assert_eq!(std::fs::read_to_string(clone.join("a.txt")).unwrap(), "a\n");
        assert!(!present(cx, o.window, "welcome"));
    }

    #[gpui_kit::test]
    fn a_clone_into_a_folder_with_files_fails_and_the_welcome_screen_stays(
        cx: &mut TestAppContext,
    ) {
        let o = open_empty(cx, &[]);
        let dest = o.dir.path().join("taken");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("x"), "").unwrap();
        update(cx, &o, move |s, window, cx| {
            s.clone_into("https://example.com/a/taken.git".into(), dest, window, cx)
        });
        assert!(
            present(cx, o.window, "dialog-details"),
            "the failure dialog"
        );
        assert!(roots(cx, &o).is_empty());
        assert!(present(cx, o.window, "welcome"));
        assert_eq!(label(cx, o.window, "status-welcome"), "Ready");
    }

    #[test]
    fn rows_fill_the_room_left_and_never_drop_below_one() {
        assert_eq!(fit_rows(1000., 500., 52., 10), 9);
        assert_eq!(fit_rows(1000., 500., 52., 3), 3);
        assert_eq!(fit_rows(400., 500., 52., 10), 1);
        assert_eq!(fit_rows(1000., 500., 52., 0), 0);
    }

    #[test]
    fn the_design_window_fits_its_three_rows() {
        let available = 900. - theme::TITLE_BAR_HEIGHT - theme::STATUS_BAR_HEIGHT;
        assert!(fit_rows(available, fixed_height(3), theme::WELCOME_RECENT_ROW, 10) >= 3);
    }

    #[test]
    fn folders_are_counted_in_words() {
        assert_eq!(detail("~/a", 1), "~/a \u{b7} 1 folder");
        assert_eq!(detail("~/a", 3), "~/a \u{b7} 3 folders");
    }
}
