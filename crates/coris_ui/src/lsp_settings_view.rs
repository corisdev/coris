//! Settings › Language servers (`019` User Story 9): a switch per folder,
//! a card of servers per folder that is on, and the folder's lasting server
//! switches as they are saved.

use std::path::{Path, PathBuf};

use coris_lsp::ServerState;
use coris_lsp::defs::Source;
use coris_lsp::installer::Origin;
use coris_settings::Scope;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};

use crate::Shell;
use crate::settings_view::{section_head, short_path};
use crate::theme::{self, color, size};
use crate::widgets::{Fonts, chip};

impl Shell {
    pub(crate) fn lsp_settings_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let roots: Vec<(String, PathBuf)> = self
            .workspace
            .projects
            .iter()
            .filter(|p| p.available)
            .map(|p| (p.name.clone(), p.root.clone()))
            .collect();
        let mut folders = card().id("lsp-page-folders");
        for (i, (name, root)) in roots.iter().enumerate() {
            folders = folders.child(self.lsp_folder_row(i, name, root, cx));
        }
        // The content keeps its height (its cards clip and would shrink)
        // and the page scrolls it.
        let mut page = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(section_head(
                "Language servers",
                "Off by default, because a language server runs code from the folder. Turn them on per folder.",
            ))
            .child(folders.mt(size(theme::SPACE_16)).test_support());
        for (name, root) in &roots {
            if self.lsp_folder_on(root, cx) {
                page = page.child(self.lsp_server_card(name, root, cx));
            }
        }
        let shown = self
            .lsp
            .read(cx)
            .last_switched
            .clone()
            .filter(|r| roots.iter().any(|(_, root)| root == r))
            .or_else(|| roots.first().map(|(_, r)| r.clone()));
        page = page.child(self.lsp_installed_card(cx));
        if let Some(root) = shown {
            page = page.children(self.lsp_saved_as(&root, cx));
        }
        div()
            .id("lsp-page")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(page)
            .test_support()
            .into_any_element()
    }

    /// Reads what is installed on a thread (`053` research R10).
    pub(crate) fn lsp_read_inventory(&mut self, cx: &mut Context<Self>) {
        let installer = &crate::lsp_offer::installs(cx).installer;
        let (data, env) = (installer.data_dir(), installer.env());
        let settings = self.settings.resolve(None).lsp;
        let rows = cx
            .background_executor()
            .spawn(async move { coris_lsp::install::inventory(&data, &settings, &env) });
        cx.spawn(async move |this, cx| {
            let rows = rows.await;
            let _ = this.update(cx, |this, cx| {
                this.lsp.update(cx, |lsp, _| lsp.installed = rows);
                cx.notify();
            });
        })
        .detach();
    }

    /// One row per package found: name, language, version, size, origin,
    /// Uninstall for Coris's copy, and Turn off or on everywhere (`053`
    /// US4, `contracts/ui.md`).
    fn lsp_installed_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.lsp.read(cx).installed.clone();
        if rows.is_empty() {
            return div().into_any_element();
        }
        let settings = self.settings.resolve(None).lsp;
        let mono = Fonts::mono(cx);
        let mut card = card().id("lsp-installed").test_support();
        for (i, row) in rows.into_iter().enumerate() {
            let package = row.package;
            let id =
                |what: &str| SharedString::from(format!("lsp-installed-{}-{what}", package.name()));
            let servers = package.servers();
            let name = match package.source() {
                Source::Npm(names) => names[0],
                _ => servers[0].name(),
            };
            let off = servers.iter().all(|kind| {
                settings
                    .servers
                    .get(kind.name())
                    .is_some_and(|s| !s.enabled)
            });
            let origin = match row.origin {
                Origin::Coris => "Installed by Coris",
                Origin::Path => "Found on PATH",
                Origin::Setting => "Set in settings",
            };
            let size_text = row
                .size_bytes
                .map(|b| format!("{} MB", crate::lsp_offer::megabytes(b)))
                .unwrap_or_default();
            let cell = |text: String| {
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .whitespace_nowrap()
                    .child(text)
            };
            card = card.child(
                div()
                    .id(id("row"))
                    .h(size(theme::LSP_PAGE_SERVER_ROW_HEIGHT))
                    .px(size(theme::SPACE_16))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .when(i > 0, |r| r.border_t_1().border_color(color(theme::BORDER)))
                    .child(
                        div()
                            .w(size(theme::LSP_PAGE_NAME_WIDTH))
                            .flex_shrink_0()
                            .truncate()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_BASE))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(name),
                    )
                    .child(
                        div()
                            .w(size(theme::LSP_PAGE_LANGUAGE_WIDTH))
                            .flex_shrink_0()
                            .text_color(color(theme::MUTED))
                            .child(package.label()),
                    )
                    .child(
                        cell(row.version.unwrap_or_default())
                            .w(size(theme::LSP_PAGE_VERSION_WIDTH))
                            .flex_shrink_0()
                            .truncate()
                            .font_family(mono.clone()),
                    )
                    .child(
                        cell(size_text)
                            .w(size(theme::LSP_PAGE_SIZE_WIDTH))
                            .flex_shrink_0(),
                    )
                    .child(
                        cell(origin.to_owned())
                            .id(id("origin"))
                            .flex_1()
                            .aria_label(origin)
                            .test_support(),
                    )
                    .when(row.origin == Origin::Coris, |r| {
                        r.child(
                            action(id("uninstall"), "Uninstall")
                                .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                                    let installer = &crate::lsp_offer::installs(cx).installer;
                                    if let Err(error) = installer.uninstall(package) {
                                        crate::toast::show(
                                            crate::toast::Toast::error(error),
                                            window,
                                            cx,
                                        );
                                    }
                                }))
                                .test_support(),
                        )
                    })
                    .child(
                        action(
                            id(if off { "on" } else { "off" }),
                            if off { "Turn on" } else { "Turn off" },
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let mut result = Ok(PathBuf::new());
                            for kind in package.servers() {
                                let key = format!("lsp.servers.{}.enabled", kind.name());
                                result = this.settings.write(Scope::User, &key, off.into());
                                if result.is_err() {
                                    break;
                                }
                            }
                            this.after_general_write(result, window, cx);
                        }))
                        .test_support(),
                    )
                    .test_support(),
            );
        }
        div()
            .mt(size(theme::SPACE_16))
            .flex()
            .flex_col()
            .gap(size(theme::SPACE_8))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color(theme::FOREGROUND_BRIGHT))
                    .child("Installed"),
            )
            .child(card)
            .into_any_element()
    }

    /// One folder: name (with the file's error under it), language,
    /// servers, On or Off and its switch (US9 s2–s3, s7).
    fn lsp_folder_row(
        &self,
        i: usize,
        name: &str,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on = self.lsp_folder_on(root, cx);
        let lsp = self.lsp.read(cx);
        let language = lsp.language(root).unwrap_or_default();
        let servers: Vec<String> = lsp
            .shown_servers(root)
            .into_iter()
            .map(|(def, _)| def.name)
            .collect();
        let servers = if servers.is_empty() {
            "No language server".to_owned()
        } else {
            servers.join(" \u{b7} ")
        };
        let error = self.settings.file(Scope::User).and_then(|file| {
            self.settings
                .errors()
                .into_iter()
                .find(|e| e.path == file)
                .map(|e| format!("{}:{}: {}", short_path(&e.path), e.line, e.message))
        });
        let label = if on { "On" } else { "Off" };
        let target = root.to_path_buf();
        div()
            .id(SharedString::from(format!("lsp-page-folder-{name}")))
            .min_h(size(theme::LSP_PAGE_FOLDER_ROW_HEIGHT))
            .px(size(theme::SPACE_16))
            .flex()
            .items_center()
            .gap(size(theme::SPACE_12))
            .when(i > 0, |r| r.border_t_1().border_color(color(theme::BORDER)))
            .child(
                div()
                    .w(size(theme::LSP_PAGE_NAME_WIDTH))
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(name.to_owned()),
                    )
                    .when_some(error, |c, error| {
                        c.child(
                            div()
                                .id(SharedString::from(format!("lsp-page-error-{name}")))
                                .text_size(theme::text(theme::TEXT_SM))
                                .text_color(color(theme::DANGER))
                                .whitespace_nowrap()
                                .aria_label(error.clone())
                                .child(error)
                                .test_support(),
                        )
                    }),
            )
            .child(
                div()
                    .w(size(theme::LSP_PAGE_LANGUAGE_WIDTH))
                    .flex_shrink_0()
                    .text_color(color(theme::MUTED))
                    .child(language),
            )
            .child(
                div()
                    .id(SharedString::from(format!("lsp-page-servers-{name}")))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .font_family(Fonts::mono(cx))
                    .text_size(theme::code(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .aria_label(servers.clone())
                    .child(servers)
                    .test_support(),
            )
            .child(
                div()
                    .text_size(theme::text(theme::TEXT_SM))
                    .text_color(color(theme::MUTED))
                    .child(label),
            )
            .child(
                switch(on)
                    .id(SharedString::from(format!("lsp-page-switch-{name}")))
                    .aria_label(label)
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.lsp.update(cx, |lsp, _| {
                            lsp.last_switched = Some(target.clone());
                        });
                        this.set_lsp_enabled(target.clone(), !on, window, cx)
                    }))
                    .test_support(),
            )
            .into_any_element()
    }

    /// The servers of a folder that is on, with their state and actions
    /// (US9 s4–s5).
    fn lsp_server_card(&self, folder: &str, root: &Path, cx: &mut Context<Self>) -> AnyElement {
        let lsp = self.lsp.read(cx);
        let Some(plan) = lsp.plan(root) else {
            return div().into_any_element();
        };
        let langs = lsp.languages.get(root);
        let rows: Vec<(String, bool, ServerState)> = plan
            .servers
            .iter()
            .map(|p| {
                let key = coris_lsp::ServerKey {
                    project_root: root.to_path_buf(),
                    server: p.def.name.clone(),
                };
                (p.def.name.clone(), p.enabled, lsp.registry.state(&key))
            })
            .filter(|(name, _, state)| {
                langs.is_none_or(|l| l.contains_key(name)) || *state != ServerState::Off
            })
            .collect();
        let mono = Fonts::mono(cx);
        let mut card = card()
            .id(SharedString::from(format!("lsp-page-card-{folder}")))
            .mt(size(theme::SPACE_10));
        for (i, (server, enabled, state)) in rows.into_iter().enumerate() {
            let (text, tint) = match (&state, enabled) {
                (_, false) => (format!("Off for {folder}"), theme::MUTED),
                // The folder is on: it starts when one of its files opens.
                (ServerState::Off, _) => (format!("Idle \u{b7} {folder}"), theme::MUTED),
                (ServerState::Stopped, _) => (format!("Stopped \u{b7} {folder}"), theme::MUTED),
                (ServerState::NotInstalled, _) => {
                    (format!("Not installed \u{b7} {folder}"), theme::WARNING)
                }
                (ServerState::Running { .. }, _) => {
                    (format!("Running \u{b7} {folder}"), theme::SUCCESS)
                }
                (ServerState::Failed { .. }, _) => {
                    (format!("Failed \u{b7} {folder}"), theme::DANGER)
                }
                _ => (format!("Starting\u{2026} \u{b7} {folder}"), theme::WARNING),
            };
            let id = |what: &str| SharedString::from(format!("lsp-page-{what}-{folder}-{server}"));
            let key = coris_lsp::ServerKey {
                project_root: root.to_path_buf(),
                server: server.clone(),
            };
            let live = enabled
                && matches!(
                    state,
                    ServerState::Running { .. } | ServerState::Failed { .. }
                );
            let off = !enabled || matches!(state, ServerState::Off | ServerState::Stopped);
            card = card.child(
                div()
                    .h(size(theme::LSP_PAGE_SERVER_ROW_HEIGHT))
                    .px(size(theme::SPACE_16))
                    .flex()
                    .items_center()
                    .gap(size(theme::SPACE_12))
                    .when(i > 0, |r| r.border_t_1().border_color(color(theme::BORDER)))
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(theme::code(theme::TEXT_BASE))
                            .text_color(color(theme::FOREGROUND_BRIGHT))
                            .child(server.clone()),
                    )
                    .child(
                        div()
                            .id(id("state"))
                            .flex_1()
                            .text_size(theme::text(theme::TEXT_SM))
                            .text_color(color(tint))
                            .aria_label(text.clone())
                            .child(text)
                            .test_support(),
                    )
                    .when(live, |r| {
                        let (restart, stop) = (key.clone(), root.to_path_buf());
                        let name = server.clone();
                        r.child(
                            action(id("restart"), "Restart")
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.lsp.update(cx, |lsp, cx| {
                                        lsp.registry.restart(&restart);
                                        cx.notify();
                                    })
                                }))
                                .test_support(),
                        )
                        .child(
                            action(id("off"), "Turn off")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    this.write_server_enabled(&stop, &name, false, window, cx)
                                }))
                                .test_support(),
                        )
                    })
                    .when(off, |r| {
                        let (start, root) = (key.clone(), root.to_path_buf());
                        let name = server.clone();
                        r.child(
                            action(id("on"), "Turn on")
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    if !enabled {
                                        this.write_server_enabled(&root, &name, true, window, cx);
                                    }
                                    this.lsp.update(cx, |lsp, cx| {
                                        lsp.registry.start(&start);
                                        cx.notify();
                                    })
                                }))
                                .test_support(),
                        )
                    }),
            );
        }
        card.test_support().into_any_element()
    }

    /// The server's switch for this folder in the user's settings: lasts
    /// across restarts, unlike Stop Server (US9 s5).
    fn write_server_enabled(
        &mut self,
        root: &Path,
        server: &str,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lsp
            .update(cx, |lsp, _| lsp.last_switched = Some(root.to_path_buf()));
        let result = self.settings.write_lsp_switch(root, server, on);
        self.after_general_write(result, window, cx);
    }

    /// The folder's server switches in the user's settings, under that
    /// file's path, when it has some (US9 s6).
    fn lsp_saved_as(&self, root: &Path, cx: &mut Context<Self>) -> Option<AnyElement> {
        let file = short_path(self.settings.user_file());
        let key = coris_settings::folder_key(root);
        let folders = self.settings.layer_value(Scope::User, "lsp.folders")?;
        let servers = folders.get(&key)?.get("servers")?;
        let value = serde_json::json!({ "folders": { key: { "servers": servers } } });
        let body = serde_json::to_string_pretty(&value).unwrap_or_default();
        let text = format!("// {file}\n\"lsp\": {body}");
        let shown = div()
            .id("lsp-page-saved-as")
            .mt(size(theme::SPACE_16))
            .py(size(theme::SPACE_10))
            .px(size(theme::SPACE_12))
            .rounded(size(theme::RADIUS_BUTTON))
            .bg(color(theme::SUNKEN))
            .font_family(Fonts::mono(cx))
            .text_size(theme::code(theme::TEXT_SM))
            .text_color(color(theme::MUTED))
            .whitespace_normal()
            .aria_label(text.clone())
            .children(
                text.lines()
                    .map(|l| div().child(l.to_owned()))
                    .collect::<Vec<_>>(),
            )
            .test_support()
            .into_any_element();
        Some(shown)
    }
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(size(theme::RADIUS_CARD))
        .border_1()
        .border_color(color(theme::BORDER_STRONG))
        .bg(color(theme::PANEL))
        .overflow_hidden()
}

/// The 34 × 20 switch of the design.
pub(crate) fn switch(on: bool) -> Div {
    div()
        .w(size(theme::GENERAL_SWITCH_WIDTH))
        .h(size(theme::GENERAL_SWITCH_HEIGHT))
        .flex_shrink_0()
        .rounded(size(theme::GENERAL_SWITCH_HEIGHT / 2.))
        .px(size(theme::SPACE_2))
        .flex()
        .items_center()
        .bg(color(if on {
            theme::SUCCESS
        } else {
            theme::BORDER_STRONG
        }))
        .when(on, |s| s.justify_end())
        .child(
            div()
                .size(size(theme::GENERAL_SWITCH_KNOB))
                .rounded_full()
                .bg(color(theme::FOREGROUND_BRIGHT)),
        )
}

fn action(id: SharedString, label: &'static str) -> gpui_kit::Stateful<Div> {
    chip()
        .id(id)
        .cursor_pointer()
        .hover(|s| s.bg(color(theme::SELECTED)))
        .child(label)
}

#[cfg(test)]
mod tests {
    use coris_lsp::testing::Script;
    use coris_lsp::{ServerKey, ServerState};
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use crate::CenterTab;
    use crate::files::tests::{Opened, write};
    use crate::git_panel::tests::{click, label, present};
    use crate::lsp::tests::{act, fake_only, is_on, open_lsp, open_off, received, user_text, wait};
    use crate::settings_view::SettingsSection;

    fn open_page(cx: &mut TestAppContext, o: &Opened) {
        act(cx, o, |s, _, cx| s.open_lsp_settings(cx));
        assert!(present(cx, o.window, "lsp-page-folders"));
    }

    fn wait_state(cx: &mut TestAppContext, o: &Opened, what: &str, f: fn(&ServerState) -> bool) {
        let shell = o.shell.clone();
        let key = ServerKey {
            project_root: o.proj(),
            server: "fake".into(),
        };
        wait(cx, what, move |cx| {
            cx.update(|cx| f(&shell.read(cx).lsp.read(cx).registry.state(&key)))
        });
    }

    #[test]
    fn the_page_sits_between_mcp_servers_and_permissions() {
        let labels: Vec<_> = SettingsSection::ALL.iter().map(|s| s.label()).collect();
        let at = labels
            .iter()
            .position(|l| *l == "Language servers")
            .unwrap();
        assert_eq!(
            (labels[at - 1], labels[at + 1]),
            ("MCP servers", "Permissions")
        );
    }

    #[gpui_kit::test]
    fn a_folder_switch_turns_it_on_and_its_servers_turn_off_for_good(cx: &mut TestAppContext) {
        let script = Script::default();
        let o = open_off(cx, fake_only(), &script);
        let before = user_text(&o);
        // The status bar menu's "Language Server Settings…" opens the page.
        click(cx, o.window, "status-lsp");
        click(cx, o.window, "lsp-settings");
        assert_eq!(cx.update(|cx| o.shell.read(cx).center), CenterTab::Settings);
        assert!(present(cx, o.window, "lsp-page-folders"));
        assert_eq!(label(cx, o.window, "lsp-page-switch-proj"), "Off");
        assert!(!present(cx, o.window, "lsp-page-card-proj"));

        click(cx, o.window, "lsp-page-switch-proj");
        assert!(is_on(cx, &o));
        assert_eq!(user_text(&o), before, "the folder's switch is not saved");
        assert!(
            !o.proj().join(".coris").exists(),
            "nothing written in the folder"
        );
        assert_eq!(label(cx, o.window, "lsp-page-switch-proj"), "On");
        assert!(!present(cx, o.window, "lsp-page-saved-as"), "nothing saved");

        // Its servers, once a file of theirs is open.
        let path = o.proj().join("a.txt");
        act(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        open_page(cx, &o);
        wait_state(cx, &o, "running", ServerState::is_running);
        cx.run_until_parked();
        assert_eq!(
            label(cx, o.window, "lsp-page-state-proj-fake"),
            "Running \u{b7} proj"
        );

        click(cx, o.window, "lsp-page-restart-proj-fake");
        received(cx, &script, "initialize", 2);
        // The row comes back once the restarted server runs.
        wait_state(cx, &o, "running again", ServerState::is_running);
        cx.run_until_parked();

        click(cx, o.window, "lsp-page-off-proj-fake");
        let user: serde_json::Value = serde_json::from_str(&user_text(&o)).unwrap();
        let key = coris_settings::folder_key(&o.proj());
        assert_eq!(
            user["lsp"]["folders"][key]["servers"]["fake"]["enabled"],
            json!(false)
        );
        assert!(
            !o.proj().join(".coris").exists(),
            "nothing written in the folder"
        );
        wait_state(cx, &o, "stopped", |s| *s == ServerState::Off);
        assert_eq!(
            label(cx, o.window, "lsp-page-state-proj-fake"),
            "Off for proj"
        );
        let saved = label(cx, o.window, "lsp-page-saved-as");
        assert!(
            saved.contains("settings.json") && saved.contains("\"fake\""),
            "{saved}"
        );

        // It lasts: the settings read again keep it off.
        act(cx, &o, |s, _, cx| s.refresh_lsp(cx));
        assert_eq!(
            label(cx, o.window, "lsp-page-state-proj-fake"),
            "Off for proj"
        );

        click(cx, o.window, "lsp-page-on-proj-fake");
        wait_state(cx, &o, "running again", ServerState::is_running);
    }

    #[gpui_kit::test]
    fn an_untrusted_folder_asks_first(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), false, &Script::default());
        let before = user_text(&o);
        open_page(cx, &o);
        click(cx, o.window, "lsp-page-switch-proj");
        assert!(present(cx, o.window, "dialog-confirm"));
        click(cx, o.window, "dialog-cancel");
        assert_eq!(user_text(&o), before);
    }

    #[gpui_kit::test]
    fn an_invalid_file_shows_its_error_and_is_left_alone(cx: &mut TestAppContext) {
        let o = open_lsp(cx, fake_only(), true, &Script::default());
        let file = cx.update(|cx| o.shell.read(cx).settings.user_file().to_path_buf());
        let dir = file.parent().unwrap().to_path_buf();
        write(&dir, "settings.json", "{ \"lsp\": ");
        act(cx, &o, move |s, _, cx| {
            s.reload_settings_in(&coris_project::FsEvent::DirChanged(dir), cx)
        });
        open_page(cx, &o);
        assert!(present(cx, o.window, "lsp-page-error-proj"));
        click(cx, o.window, "lsp-page-switch-proj");
        assert!(!is_on(cx, &o), "the switch needs no file");
        assert_eq!(user_text(&o), "{ \"lsp\": ");
    }
}
