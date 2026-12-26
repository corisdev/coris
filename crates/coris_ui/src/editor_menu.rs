//! The context menu of a file's text (`084`). What it holds is decided in
//! `coris_workspace::editor_menu`; here its facts are gathered, the popup is
//! opened, and the commands that put code in the chat act.

use coris_workspace::editor_menu::{DiffPlace, Entry, Place, diff_entries, groups};
use coris_workspace::palette::binding_label;
use gpui_kit::base::POPUP_PRIORITY;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, Context, DismissEvent, Entity, FocusHandle, Focusable as _,
    IntoElement, KeyContext, ParentElement as _, Pixels, Point, Styled as _, Subscription, Window,
    anchored, deferred, div, px,
};

use crate::diff_view::DiffId;
use crate::editor::DocId;
use crate::palette::{binding_of_action, keystrokes_text};
use crate::theme::{self, color, size};
use crate::{CenterTab, Shell};

/// The space kept between the menu and the window's edges.
const EDGE: Pixels = px(8.);

/// The menu while it is open.
pub(crate) struct OpenMenu {
    pub(crate) of: CenterTab,
    at: Point<Pixels>,
    popup: Entity<PopupMenu>,
    _closed: Subscription,
}

/// An item as in the app's other menus: its name, and its key at the end.
fn row(label: &'static str, enabled: bool, keys: &str) -> impl IntoElement + use<> {
    div()
        .flex_1()
        .h(size(theme::MENU_ITEM_HEIGHT))
        .flex()
        .items_center()
        .justify_between()
        .gap(size(theme::SPACE_8))
        .text_size(theme::text(theme::TEXT_BASE))
        .child(label)
        .child(
            div()
                .text_size(theme::text(theme::TEXT_SM))
                .text_color(color(theme::MUTED))
                .child(keys.to_owned()),
        )
        .when(!enabled, |row| row.opacity(theme::DISABLED_OPACITY))
}

/// `menu` with `entries`, whose actions run as if their keys were pressed in
/// `text`.
fn with_entries(
    mut menu: PopupMenu,
    entries: Vec<Entry>,
    text: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    for entry in entries {
        if !entry.children.is_empty() {
            let (children, text) = (entry.children, text.clone());
            menu = menu.submenu(entry.label, window, cx, move |menu, window, cx| {
                let menu = (menu.action_context(text.clone())).min_w(size(theme::TAB_MENU_WIDTH));
                with_entries(menu, children.clone(), &text, window, cx)
            });
        } else if let Ok(action) = cx.build_action(entry.action, None) {
            let keys = keys_in_text(window, &*action, text, cx);
            let (label, enabled) = (entry.label, entry.enabled);
            let name = match &entry.reason {
                Some(reason) => format!("{label}, not available: {reason}"),
                None => label.to_owned(),
            };
            menu = menu.item(
                PopupMenuItem::element(move |_, _| match entry.reason.clone() {
                    Some(reason) => crate::code_actions::row(label.into(), Some(reason.into()))
                        .into_any_element(),
                    None => row(label, enabled, &keys).into_any_element(),
                })
                .accessibility_label(name)
                .action(action)
                .disabled(!enabled),
            );
        }
    }
    menu
}

/// The key that runs `action` in the text `text`, so the editor's own ones
/// (Cut, Copy, …) are found too (FR-007).
pub(crate) fn keys_in_text(
    window: &Window,
    action: &dyn Action,
    text: &FocusHandle,
    cx: &App,
) -> String {
    match window.highest_precedence_binding_for_action_in(action, text) {
        Some(binding) => binding_label(&keystrokes_text(&binding)),
        None => {
            let context = KeyContext::parse(crate::editing::CONTEXT).ok();
            binding_of_action(window, action, &context, cx)
        }
    }
}

impl Shell {
    /// What the menu of open file `id` depends on. Reads memory only: no
    /// server, git or disk is asked (FR-008).
    fn editor_menu_place(&self, id: DocId, cx: &App) -> Option<Place> {
        let doc = self.editors.read(cx).doc(id)?;
        let offers = self.lsp.read(cx).registry.offers(&doc.path);
        let blamed = matches!(self.blame.docs.get(&id), Some(Ok(_)));
        let repos = &self.git.read(cx).repos;
        Some(Place {
            definition: offers.definition,
            type_definition: offers.type_definition,
            implementation: offers.implementation,
            references: offers.references,
            calls: offers.calls,
            code_action: offers.code_action,
            problem: !self.problems_at_cursor(id, cx).is_empty(),
            rename: offers.rename,
            format: offers.format,
            format_selection: offers.format_selection,
            selection: !doc.state.read(cx).selected_range().is_empty(),
            read_only: doc.read_only,
            repository: blamed || repos.iter().any(|r| doc.path.starts_with(&r.root)),
            tests: self.file_has_tests(),
        })
    }

    /// Opens the menu of file `id` at `at`. The component has moved the
    /// cursor there already, unless the click was in the selection.
    pub(crate) fn open_editor_menu(
        &mut self,
        id: DocId,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self.editor_menu_place(id, cx) else {
            return;
        };
        let Some(text) = (self.editors.read(cx).doc(id)).map(|d| d.state.focus_handle(cx)) else {
            return;
        };
        self.open_menu_of(CenterTab::File(id), groups(&place), text, at, window, cx);
    }

    /// Opens the menu of the code of diff `id` at `at`, which was made its
    /// place (`078` FR-013).
    pub(crate) fn open_diff_menu(
        &mut self,
        id: DiffId,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(focus) = self.diffs.read(cx).tab(id).map(|t| t.focus.clone()) else {
            return;
        };
        let entries = diff_entries(&self.diff_menu_place(id, cx));
        self.open_menu_of(CenterTab::Diff(id), vec![entries], focus, at, window, cx);
    }

    /// What the menu of diff `id` depends on at its place. Reads memory only,
    /// so a file changed on disk since is found when the command runs.
    pub(crate) fn diff_menu_place(&self, id: DiffId, cx: &App) -> DiffPlace {
        let Some(tab) = self.diffs.read(cx).tab(id) else {
            return DiffPlace::default();
        };
        let Some(place) = &tab.place else {
            let current = tab.key.shows_file_now(false);
            return DiffPlace {
                current,
                ..DiffPlace::default()
            };
        };
        let path = tab.key.root().join(&place.path);
        let repo = (self.git.read(cx).repos.iter()).find(|r| r.root == tab.key.root());
        let unstaged = repo.and_then(|r| r.status.as_ref()).is_some_and(|status| {
            let mut changes = status.changes.iter();
            changes.any(|c| !c.staged && c.path == place.path)
        });
        // An edit in an open tab, saved or not.
        let editors = self.editors.read(cx);
        let doc = editors.find(&path).and_then(|id| editors.doc(id));
        let moved = doc.is_some_and(|doc| {
            let now = doc.state.read(cx).value();
            let then = tab.data.text_of(place).unwrap_or_default();
            coris_git::line_now(then, &now, place.line as usize - 1).is_none()
        });
        let registry = &self.lsp.read(cx).registry;
        let (standing, offers) = (registry.standing(&path), registry.offers(&path));
        DiffPlace {
            old_side: place.old_side,
            current: tab.key.shows_file_now(unstaged) && !moved,
            unserved: standing.reason(&self.lsp_folder_name(&path, cx)),
            server: match standing {
                coris_lsp::Standing::Ready(servers) => servers[0].clone(),
                _ => String::new(),
            },
            definition: offers.definition,
            references: offers.references,
            calls: offers.calls,
        }
    }

    /// Opens a menu of `groups` at `at`, whose actions run in `text`.
    fn open_menu_of(
        &mut self,
        of: CenterTab,
        groups: Vec<Vec<Entry>>,
        text: FocusHandle,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let height = window.viewport_size().height - EDGE * 2.;
        let popup = PopupMenu::build(window, cx, |mut menu, window, cx| {
            // The actions run as if their keys were pressed in the text.
            menu = menu
                .action_context(text.clone())
                .min_w(size(theme::TAB_MENU_WIDTH))
                .max_h(height)
                .scrollable(true);
            for (n, group) in groups.into_iter().enumerate() {
                if n > 0 {
                    menu = menu.separator();
                }
                menu = with_entries(menu, group, &text, window, cx);
            }
            menu
        });
        let closed = cx.subscribe(&popup, |this, _, _: &DismissEvent, cx| {
            this.editor_menu = None;
            cx.notify();
        });
        popup.focus_handle(cx).focus(window, cx);
        self.editor_menu = Some(OpenMenu {
            of,
            at,
            popup,
            _closed: closed,
        });
        cx.notify();
    }

    pub(crate) fn render_editor_menu(&self) -> Option<AnyElement> {
        let menu = self.editor_menu.as_ref()?;
        let popup = anchored()
            .position(menu.at)
            .snap_to_window_with_margin(EDGE)
            .child(menu.popup.clone());
        let layer = div().absolute().child(popup);
        Some(
            deferred(layer)
                .with_priority(POPUP_PRIORITY)
                .into_any_element(),
        )
    }

    /// Whether the file in front shows its text with some of it selected.
    pub(crate) fn has_text_selection(&self, cx: &App) -> bool {
        let doc = self
            .active_doc()
            .and_then(|id| self.editors.read(cx).doc(id));
        self.front(cx).text && doc.is_some_and(|d| !d.state.read(cx).selected_range().is_empty())
    }

    /// Add File to Chat: a mention of the file in front (US4.2).
    pub(crate) fn add_file_to_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.active_path(cx) {
            self.mention_in_chat(path, None, " ", window, cx);
        }
    }

    /// Add Selection to Chat and Explain: a mention of the selected lines,
    /// then `tail` (US4.1, US4.3). Nothing without a selection.
    pub(crate) fn add_selection_to_chat(
        &mut self,
        tail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_text_selection(cx) {
            return;
        }
        let (Some(id), Some(path)) = (self.active_doc(), self.active_path(cx)) else {
            return;
        };
        let (first, last) = self.editors.read(cx).selected_lines(id, cx);
        let lines = first as u32..=last as u32;
        self.mention_in_chat(path, Some(lines), tail, window, cx);
    }
}

/// What Explain writes after the mention.
pub(crate) const EXPLAIN: &str = " Explain this code.";

#[cfg(test)]
pub(crate) mod tests {
    use coris_lsp::testing::Script;
    use coris_workspace::groups::Side;
    use coris_workspace::menu::palette_entries;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{Modifiers, MouseButton, Role, TestAppContext, VisualTestContext};

    use super::*;
    use crate::edit_commands::tests::{git, open, open_read_only, press, select, shown, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{present, with};
    use crate::keymap_view::CATALOGUE;
    use crate::lsp::tests::{act, fake_only, open_lsp, received, wait};

    /// The labels, "-" before a disabled one.
    pub(crate) fn items(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, _| {
            let items = w.find_all_by_role(Role::MenuItem);
            items
                .iter()
                .map(|i| {
                    let off = if i.disabled() == Some(true) { "-" } else { "" };
                    format!("{off}{}", i.label().unwrap_or_default())
                })
                .collect()
        })
    }

    /// Right-clicks the character at byte `at` of the file in front.
    fn right_click(cx: &mut TestAppContext, o: &Opened, at: usize) {
        let point = act(cx, o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            let state = s.editors.read(cx).doc(id).unwrap().state.clone();
            let bounds = state.read(cx).range_to_bounds(&(at..at)).unwrap();
            gpui_kit::point(bounds.left() + px(2.), bounds.center().y)
        });
        right_click_at(cx, o, point);
    }

    fn right_click_at(cx: &mut TestAppContext, o: &Opened, point: Point<Pixels>) {
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(point, None, Modifiers::default());
        mouse.simulate_mouse_down(point, MouseButton::Right, Modifiers::default());
        mouse.simulate_mouse_up(point, MouseButton::Right, Modifiers::default());
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    pub(crate) fn pick(cx: &mut TestAppContext, o: &Opened, label: &str) {
        let label = label.to_owned();
        let at = with(cx, o.window, move |w, _| {
            w.find_by_label(&label).bounds().center()
        });
        let mut mouse = VisualTestContext::from_window(o.window.into(), cx);
        mouse.simulate_mouse_move(at, None, Modifiers::default());
        mouse.simulate_click(at, Modifiers::default());
        cx.run_until_parked();
        with(cx, o.window, |_, _| {});
    }

    fn is_open(cx: &mut TestAppContext, o: &Opened) -> bool {
        cx.update(|cx| o.shell.read(cx).editor_menu.is_some())
    }

    fn text_focused(cx: &mut TestAppContext, o: &Opened) -> bool {
        act(cx, o, |s, w, cx| {
            let id = s.active_doc().unwrap();
            let doc = s.editors.read(cx).doc(id).unwrap();
            doc.state.focus_handle(cx).is_focused(w)
        })
    }

    /// US1.2, US1.3, US1.7: no server and no repository.
    #[gpui_kit::test]
    fn a_right_click_moves_the_cursor_but_keeps_a_selection_it_is_in(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "foo bar\nfoo\n"));
        open(cx, &o, "a.rs");
        select(cx, &o, &[(0..3, false)]);
        right_click(cx, &o, 1);
        let all = [
            "Add Selection to Chat",
            "Explain",
            "Change All Occurrences",
            "Cut",
            "Copy",
            "Paste",
            "Select All",
            "Command Palette\u{2026}",
        ];
        assert_eq!(items(cx, &o), all);
        assert_eq!(shown(cx, &o).1[0].range, 0..3);

        press(cx, &o, "escape");
        assert!(!is_open(cx, &o));
        assert!(text_focused(cx, &o));

        right_click(cx, &o, 9);
        assert_eq!(shown(cx, &o).1[0].range, 9..9);
        let none = items(cx, &o);
        assert_eq!(none[..2], ["Add File to Chat", "-Explain"]);
        assert_eq!(none[3..5], ["-Cut", "-Copy"]);
    }

    /// US1.1, US1.7, US3.6: what the server offers.
    #[gpui_kit::test]
    fn the_items_follow_what_the_server_offers(cx: &mut TestAppContext) {
        let first = |cx: &mut TestAppContext, script: Script| {
            let o = open_lsp(cx, fake_only(), true, &script);
            open(cx, &o, "a.txt");
            received(cx, &script, "textDocument/didOpen", 1);
            let before = script.recorder.with("textDocument/definition").len();
            right_click(cx, &o, 1);
            let asked = script.recorder.with("textDocument/references").len()
                + script.recorder.with("textDocument/implementation").len()
                + script.recorder.with("textDocument/typeDefinition").len();
            assert_eq!((before, asked), (0, 0), "opening asks for no places");
            let items = items(cx, &o);
            let end = items.iter().position(|i| i == "Add File to Chat").unwrap();
            items[..end].to_vec()
        };
        assert_eq!(
            first(cx, Script::default()),
            [
                "Go to Definition",
                "Go to Type Definition",
                "Go to Implementations",
                "Peek",
                "Find All References",
                "Find All Implementations"
            ]
        );
        let part = Script {
            capabilities: Some(serde_json::json!({
                "textDocumentSync": { "openClose": true, "change": 2 },
                "definitionProvider": true
            })),
            ..Script::default()
        };
        assert_eq!(first(cx, part), ["Go to Definition", "Peek"]);
    }

    /// FR-008, SC-002: a server that never answers does not hold the menu.
    #[gpui_kit::test]
    fn a_server_that_hangs_does_not_hold_the_menu(cx: &mut TestAppContext) {
        let hang = ["definition", "references", "hover", "documentSymbol"];
        let script = Script {
            hang: hang.map(|m| format!("textDocument/{m}")).to_vec(),
            ..Script::default()
        };
        let o = open_lsp(cx, fake_only(), true, &script);
        let id = open(cx, &o, "a.txt");
        received(cx, &script, "textDocument/didOpen", 1);
        let start = std::time::Instant::now();
        act(cx, &o, |s, w, cx| {
            s.open_editor_menu(id, gpui_kit::point(px(400.), px(200.)), w, cx)
        });
        let took = start.elapsed();
        assert!(present(cx, o.window, "popup-menu"));
        assert!(took < std::time::Duration::from_millis(100), "{took:?}");
    }

    /// US1.5: an item acts in the text, by mouse and by Enter.
    #[gpui_kit::test]
    fn picked_items_act_in_the_text(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "foo bar\nfoo\n"));
        open(cx, &o, "a.rs");
        right_click(cx, &o, 1);
        pick(cx, &o, "Change All Occurrences");
        assert!(!is_open(cx, &o));
        type_in(cx, &o, "x");
        assert_eq!(shown(cx, &o).0, "x bar\nx\n");

        select(cx, &o, &[(2..5, false)]);
        right_click(cx, &o, 3);
        pick(cx, &o, "Cut");
        assert_eq!(shown(cx, &o).0, "x \nx\n");

        // Down past Add File to Chat, over Explain, to the third.
        right_click(cx, &o, 0);
        press(cx, &o, "down");
        press(cx, &o, "down");
        press(cx, &o, "enter");
        assert!(!is_open(cx, &o));
        type_in(cx, &o, "y");
        assert_eq!(shown(cx, &o).0, "y \ny\n");

        right_click(cx, &o, 0);
        pick(cx, &o, "Command Palette\u{2026}");
        assert!(present(cx, o.window, "quick-pick"));
    }

    /// US1.8, FR-006.
    #[gpui_kit::test]
    fn a_read_only_file_and_one_in_a_repository(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.rs", "foo bar\n");
            git(p, &["init", "-q"]);
        });
        open_read_only(cx, &o, "a.rs");
        wait(cx, "the repository", |cx| {
            cx.update(|cx| !o.shell.read(cx).git.read(cx).repos.is_empty())
        });
        select(cx, &o, &[(0..3, false)]);
        right_click(cx, &o, 1);
        assert_eq!(
            items(cx, &o)[2..],
            [
                "-Change All Occurrences",
                "Toggle File Blame",
                "Copy Remote URL + Line",
                "-Cut",
                "Copy",
                "-Paste",
                "Select All",
                "Command Palette\u{2026}"
            ]
        );
    }

    /// Edge cases: the group clicked, a low window, a tab that closes.
    #[gpui_kit::test]
    fn the_menu_belongs_to_the_text_clicked_and_stays_in_the_window(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| {
            write(p, "a.rs", "aaa\n");
            write(p, "b.rs", "bbb\n");
        });
        let a = open(cx, &o, "a.rs");
        let at = act(cx, &o, |s, _, cx| {
            let state = s.editors.read(cx).doc(a).unwrap().state.clone();
            let bounds = state.read(cx).range_to_bounds(&(1..1)).unwrap();
            gpui_kit::point(bounds.left(), bounds.center().y)
        });
        let b = open(cx, &o, "b.rs");
        act(cx, &o, |s, w, cx| {
            s.split_tab(crate::CenterTab::File(b), Side::Right, w, cx)
        });
        assert_eq!(act(cx, &o, |s, _, _| s.active_doc()), Some(b));
        right_click_at(cx, &o, at);
        assert_eq!(act(cx, &o, |s, _, _| s.active_doc()), Some(a));
        pick(cx, &o, "Select All");
        assert_eq!(shown(cx, &o).1[0].range, 0..4);

        cx.simulate_window_resize(o.window.into(), gpui_kit::size(px(900.), px(220.)));
        cx.run_until_parked();
        act(cx, &o, |s, w, cx| {
            s.open_editor_menu(a, gpui_kit::point(px(400.), px(200.)), w, cx)
        });
        let menu = with(cx, o.window, |w, _| w.find("popup-menu").bounds());
        assert!(
            menu.top() >= px(0.) && menu.bottom() <= px(220.),
            "{menu:?}"
        );
        act(cx, &o, |s, _, cx| s.close_doc(a, cx));
        assert!(!is_open(cx, &o));
    }

    /// FR-021: a command has one name in the menu, the bar, the palette and
    /// Settings › Keymap, but for the differences FR-009 allows.
    #[gpui_kit::test]
    fn a_command_has_one_name_everywhere(cx: &mut TestAppContext) {
        let _o = open_proj(cx, |_| {});
        let every = |selection| {
            groups(&Place {
                definition: true,
                type_definition: true,
                implementation: true,
                references: true,
                calls: true,
                code_action: true,
                problem: true,
                rename: true,
                format: true,
                format_selection: true,
                selection,
                read_only: false,
                repository: true,
                tests: true,
            })
        };
        let palette = palette_entries();
        let commands = crate::palette::tests::command_rows();
        let entries = (every(true).into_iter().chain(every(false))).flatten();
        let entries = entries.flat_map(|e| match e.children.is_empty() {
            true => vec![e],
            false => e.children,
        });
        // The editor's own, and Copy Remote URL, have no row in Keymap.
        let not_in_keymap = ["input::", "editor::CopyRemoteUrl"];
        for Entry { label, action, .. } in entries {
            let label = label.trim_end_matches('\u{2026}');
            let known = |title: &str| title.ends_with(&format!(": {label}"));
            let in_bar = palette.iter().find(|e| e.action == action);
            if let Some(entry) = in_bar {
                let other = entry.aliases.iter().any(|a| a == label);
                assert!(known(&entry.title) || other, "{label}: {}", entry.title);
            } else if action != "editor::CopyRemoteUrl" {
                assert!(commands.iter().any(|t| known(t)), "{label}");
            }
            if not_in_keymap.iter().any(|n| action.starts_with(n)) {
                continue;
            }
            let row = CATALOGUE.iter().find(|c| c.action == action);
            let name = match label {
                "Change All Occurrences" => "Select All Occurrences",
                "Command Palette" => "Show All Commands",
                label => label,
            };
            assert_eq!(row.expect(action).label, name);
        }
        for row in CATALOGUE {
            for (n, word) in row.label.split(' ').enumerate() {
                let small = ["to", "and", "at", "in", "the", "of", "without"].contains(&word);
                let capital = word.starts_with(|c: char| c.is_uppercase());
                assert!(capital || (n > 0 && small), "{}", row.label);
            }
        }
    }

    /// US1.9, US2.4, R7: both keys act, today's is shown, and `keymap.json`
    /// still binds the command by its action.
    #[gpui_kit::test]
    fn both_keys_act_and_the_menu_shows_todays(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "a.rs", "foo bar\nfoo\n"));
        open(cx, &o, "a.rs");
        let keys = |cx: &mut TestAppContext, action: &'static str| {
            with(cx, o.window, |w, cx| {
                let action = cx.build_action(action, None).unwrap();
                let shell = o.shell.read(cx);
                let doc = shell.editors.read(cx).doc(shell.active_doc().unwrap());
                let text = doc.unwrap().state.focus_handle(cx);
                keys_in_text(w, &*action, &text, cx)
            })
        };
        let mac = cfg!(target_os = "macos");
        let all = if mac { "cmd-shift-l" } else { "ctrl-shift-l" };
        assert_eq!(keys(cx, "menu::GoToReferences"), binding_label("shift-f12"));
        assert_eq!(keys(cx, "menu::SelectAllOccurrences"), binding_label(all));
        for (action, key) in [
            ("Cut", "x"),
            ("Copy", "c"),
            ("Paste", "v"),
            ("SelectAll", "a"),
        ] {
            let key = format!("{}-{key}", if mac { "cmd" } else { "ctrl" });
            let action = format!("input::{action}").leak();
            assert_eq!(keys(cx, action), binding_label(&key));
        }
        for key in [all, if mac { "cmd-f2" } else { "ctrl-f2" }] {
            select(cx, &o, &[(1..1, false)]);
            press(cx, &o, key);
            assert_eq!(shown(cx, &o).1.len(), 2, "{key}");
        }

        let o = open_proj(cx, |p| {
            let user = p.parent().unwrap().join("user");
            let keymap = r#"[{ "keys": "alt-shift-j", "action": "menu::GoToReferences" }]"#;
            write(&user, "keymap.json", keymap);
            write(p, "a.rs", "foo\n");
        });
        let shown = with(cx, o.window, |w, cx| {
            let context = KeyContext::parse(crate::editing::CONTEXT).ok();
            binding_of_action(w, &crate::menus::GoToReferences, &context, cx)
        });
        assert_eq!(shown, binding_label("alt-shift-j"));
    }

    /// US4.6: with no session, the New session box gets the file's path.
    #[gpui_kit::test]
    fn without_a_session_the_draft_names_the_file_by_its_path(cx: &mut TestAppContext) {
        let o = open_proj(cx, |p| write(p, "src/a.rs", "one\ntwo\nthree\n"));
        open(cx, &o, "src/a.rs");
        let draft = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let draft = o.shell.read(cx).draft.clone().unwrap();
                draft.read(cx).task.read(cx).value().to_string()
            })
        };
        // The end at the start of line 3 does not count it.
        select(cx, &o, &[(1..8, false)]);
        right_click(cx, &o, 2);
        pick(cx, &o, "Add Selection to Chat");
        assert_eq!(draft(cx), "@src/a.rs:1\u{2013}2 ");
        open(cx, &o, "src/a.rs");
        right_click(cx, &o, 9);
        pick(cx, &o, "Add File to Chat");
        assert_eq!(draft(cx), "@src/a.rs:1\u{2013}2 @src/a.rs ");
        let sessions = cx.update(|cx| o.shell.read(cx).agents.read(cx).sessions().len());
        assert_eq!(sessions, 0);
    }

    mod with_a_session {
        use coris_agent::testing::{Script as AgentScript, Step};
        use coris_agent::{Entry, MentionTarget, TokenKind};

        use super::*;
        use crate::agent_sessions::window_tests as agent;

        /// US4.1 to US4.5, US4.7, SC-005.
        #[gpui_kit::test]
        fn the_message_box_is_filled_and_nothing_is_sent(cx: &mut TestAppContext) {
            let script = AgentScript::new().on_prompt("*", vec![Step::say("", &["ok"])]);
            let o = agent::open_with(cx, script, "", |p| write(p, "m.rs", "one\ntwo\nthree\n"));
            let id = agent::start(cx, &o, "");
            agent::wait_idle(cx, &o, &id);
            let agents = agent::agents(cx, &o);
            let composer = cx.update(|cx| agents.read(cx).session(&id).unwrap().composer.clone());
            with(cx, o.window, |window, cx| {
                composer.update(cx, |c, cx| c.set_value("look", window, cx))
            });

            // Two selections: the main one counts.
            open(cx, &o, "m.rs");
            select(cx, &o, &[(4..7, false), (8..9, false)]);
            act(cx, &o, |s, w, cx| s.add_selection_to_chat(" ", w, cx));
            open(cx, &o, "m.rs");
            select(cx, &o, &[(0..5, false)]);
            right_click(cx, &o, 1);
            pick(cx, &o, "Explain");
            open(cx, &o, "m.rs");
            right_click(cx, &o, 9);
            pick(cx, &o, "Add File to Chat");

            let (center, text) = cx.update(|cx| {
                let center = o.shell.read(cx).center;
                (center, composer.read(cx).value().to_string())
            });
            assert_eq!(center, crate::CenterTab::Chat);
            assert_eq!(
                text,
                "look @m.rs:2 @m.rs:1\u{2013}2 Explain this code. @m.rs "
            );
            assert!(with(cx, o.window, |w, cx| {
                composer.focus_handle(cx).is_focused(w)
            }));
            let mut lines: Vec<_> = cx.update(|cx| {
                let agents = agents.read(cx);
                let kinds = agents.session(&id).unwrap().token_kinds.values();
                kinds
                    .map(|kind| match kind {
                        TokenKind::Mention(m) => match &m.target {
                            MentionTarget::Range { lines, .. } => Some(lines.clone()),
                            MentionTarget::Path(path) => {
                                assert!(path.ends_with("m.rs"));
                                None
                            }
                            other => panic!("{other:?}"),
                        },
                        other => panic!("{other:?}"),
                    })
                    .collect()
            });
            lines.sort_by_key(|l| l.as_ref().map(|l| *l.start()));
            assert_eq!(lines, [None, Some(1..=2), Some(2..=2)]);
            let sent = (agent::entries(cx, &o, &id).into_iter())
                .filter(|e| matches!(e, Entry::User { .. }))
                .count();
            assert_eq!(sent, 0);
        }
    }
}
