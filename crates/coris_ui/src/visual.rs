//! Screenshots of the real window, rendered off screen with Metal, to compare
//! with the design by eye (`docs/DESIGN-SYNC.md`):
//!
//! ```sh
//! cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [files|search[=query]|changes|graph|rebase=<summary>|chat[=review|model|mode|usage|more|queue|history|agents|long]|new-session|settings|general[=user]|git[=user]|permissions|keymap|palette[=query]|quick-pick=<files|commands|recent>|welcome]
//! ```
//!
//! `welcome` ignores the folder: no workspace, with the sample rows of
//! `009` R9.
//!
//! `chat` and `new-session` run `coris-fake-agent` from the same target
//! directory, built first with
//!
//! ```sh
//! cargo build -p coris_agent --features test-support --bin coris-fake-agent
//! ```

use std::path::Path;
use std::sync::Arc;

use gpui_kit::base::Root;
use gpui_kit::{AppContext as _, VisualTestAppContext, px, size};

use crate::startup::{Boot, open_path};
use crate::widgets::Fonts;
use crate::{
    RightTab, Shell, apply_theme, assets, editing, git_panel, searching, terminals, theme,
};

/// Opens `folder` in a 1440×900 off-screen window, shows `view` in the right
/// sidebar and writes the frame to `out`. Must run on the main thread.
pub fn screenshot(folder: &Path, out: &Path, view: &str) {
    let (view, query) = view.split_once('=').unwrap_or((view, ""));
    let right = match view {
        "search" => RightTab::Search,
        "changes" => RightTab::Changes,
        "tasks" => RightTab::Tasks,
        _ => RightTab::Files,
    };
    let mut cx = VisualTestAppContext::with_asset_source(
        gpui_kit::platform::current_platform(false),
        Arc::new(assets::Assets),
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        Fonts::install(cx);
        apply_theme(cx);
        git_panel::init(cx);
        editing::init(cx);
        crate::agent_sessions::init(cx);
        crate::composer::init(cx);
        searching::init(cx);
        terminals::init(cx);
        crate::graph_view::init(cx);
        crate::split::init(cx);
        crate::settings_view::init(cx);
        crate::palette::init(cx);
        crate::init_shell_keys(cx);
        crate::menus::init(cx);
        crate::keymap_view::init(cx);
    });
    let workspace = if view == "welcome" {
        coris_workspace::Workspace::default()
    } else {
        open_path(&folder.canonicalize().expect("the folder exists")).expect("opens")
    };
    let user_dir = std::env::temp_dir().join("coris-shot");
    // The fake agent, for the agent views only.
    std::fs::create_dir_all(&user_dir).expect("the shot's user folder");
    let settings = user_dir.join("settings.json");
    if matches!(view, "chat" | "new-session") {
        let fake = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.parent()?.join("coris-fake-agent")))
            .filter(|p| p.exists())
            .expect("build coris-fake-agent first (see the module docs)");
        std::fs::write(
            &settings,
            format!(
                r#"{{ "agents": {{ "fake": {{ "name": "Fake", "acp": {{ "program": {}, "args": ["--script", "demo"] }} }} }} }}"#,
                serde_json::Value::from(fake.display().to_string())
            ),
        )
        .expect("the shot's settings");
    } else {
        let _ = std::fs::remove_file(&settings);
    }
    // `keymap`: one changed binding that clashes, as the design shows (`017`).
    let keymap = user_dir.join("keymap.json");
    if view == "keymap" {
        let sidebar = if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        };
        std::fs::write(
            &keymap,
            format!(r#"[ {{ "keys": "{sidebar}", "action": "palette::OpenCommands" }} ]"#),
        )
        .expect("the shot's keymap");
    } else {
        let _ = std::fs::remove_file(&keymap);
    }
    let mut shell = None;
    let window = cx
        .open_offscreen_window(
            size(px(theme::WINDOW_WIDTH), px(theme::WINDOW_HEIGHT)),
            |window, cx| {
                let boot = Boot::for_test(workspace, &user_dir);
                let view = cx.new(|cx| Shell::new(boot, window, cx));
                shell = Some(view.clone());
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .expect("an off-screen window");
    let shell = shell.expect("the window ran its builder");
    for _ in 0..20 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update(|cx| shell.update(cx, |shell, cx| shell.select_right(right, cx)));
    if !query.is_empty() {
        let search = cx.update(|cx| shell.read(cx).search.clone());
        cx.update_window(window.into(), |_, window, cx| {
            search.update(cx, |search, cx| search.set_query(query, window, cx))
        })
        .expect("the window is open");
    }
    if view == "settings" {
        cx.update(|cx| shell.update(cx, |shell, cx| shell.open_settings(cx)));
    }
    if view == "welcome" {
        cx.update(|cx| {
            shell.update(cx, |shell, cx| {
                shell.welcome.sample = true;
                cx.notify();
            })
        });
    }
    // `general` shows the first folder's scope: inherited values and the
    // locked user-only sections; `general=user` the user's own (`014`).
    if view == "general" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::General,
                    window,
                    cx,
                );
                let folder = shell.workspace.projects.first().map(|p| p.root.clone());
                if let (Some(root), false) = (folder, query == "user") {
                    shell.select_general_scope(
                        crate::general_view::GeneralScope::Folder(root),
                        window,
                        cx,
                    );
                }
            })
        })
        .expect("the window is open");
    }
    // `git` shows the first folder's scope, `git=user` the locked
    // per-repository groups (`026`).
    if view == "git" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let folder = shell.workspace.projects.first().map(|p| p.root.clone());
                let root = folder.filter(|_| query != "user");
                shell.open_git_settings(root, window, cx);
            })
        })
        .expect("the window is open");
    }
    // `permissions` shows the user's scope (`015`).
    if view == "permissions" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::Permissions,
                    window,
                    cx,
                );
            })
        })
        .expect("the window is open");
    }
    if view == "keymap" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_settings(cx);
                shell.select_settings_section(
                    crate::settings_view::SettingsSection::Keymap,
                    window,
                    cx,
                );
                shell.start_recording("composer::NextMode", cx);
            })
        })
        .expect("the window is open");
    }
    // `palette=query` opens the quick pick on that query; `quick-pick=<mode>`
    // opens it in the Files, Commands or Recent mode (`008`).
    if view == "palette" || view == "quick-pick" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| match (view, query) {
                ("quick-pick", "commands") => shell.open_palette_commands(window, cx),
                ("quick-pick", "recent") => shell.open_palette_recent(window, cx),
                ("quick-pick", _) => shell.open_palette_files(window, cx),
                _ => {
                    shell.toggle_palette(window, cx);
                    if let Some(palette) = shell.palette.clone() {
                        palette.update(cx, |p, cx| p.set_query(query, window, cx));
                    }
                }
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "graph" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
        // `graph=filter` opens the Branches list.
        if query == "filter" {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    shell.graph.update(cx, |graph, cx| {
                        graph.menu = Some(crate::graph_view::GraphMenu::Filter);
                        cx.notify();
                    })
                })
            });
        }
        // `graph=N` opens the details of the Nth commit.
        if let Ok(at) = query.parse::<usize>() {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| {
                    let id = shell
                        .graph
                        .read(cx)
                        .rows
                        .get(at)
                        .map(|r| r.commit.id.clone());
                    shell.graph_select(id, cx);
                })
            });
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `rebase=<summary>` opens Interactive Rebase onto that commit.
    if view == "rebase" {
        let wait = |cx: &mut VisualTestAppContext| {
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cx.run_until_parked();
                cx.advance_clock(std::time::Duration::from_millis(100));
            }
        };
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_graph(window, cx))
        })
        .expect("the window is open");
        wait(&mut cx);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                let onto = shell
                    .graph
                    .read(cx)
                    .rows
                    .iter()
                    .find(|r| r.commit.summary == query)
                    .map(|r| r.commit.id.clone());
                if let Some(onto) = onto {
                    shell.open_rebase(0, onto, window, cx);
                }
            })
        })
        .expect("the window is open");
        wait(&mut cx);
    }
    // `open=<path>` opens a file of the folder as the Explorer does (a
    // Markdown file rendered); `tabmenu=<path>` also opens its tab's menu.
    if view == "tabmenu" {
        let path = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_file(path, window, cx);
                let id = shell.active_doc().expect("the file opened");
                shell.open_tab_menu(
                    id,
                    gpui_kit::point(gpui_kit::px(420.), gpui_kit::px(80.)),
                    cx,
                );
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `groups=<a>,<b>` opens both files and splits the second to the right
    // (`011` US4).
    if view == "groups" {
        let paths: Vec<_> = query.split(',').map(|p| folder.join(p)).collect();
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                for path in paths {
                    shell.open_file(path, window, cx);
                }
                if let Some(id) = shell.active_doc() {
                    shell.split_tab(
                        crate::CenterTab::File(id),
                        coris_workspace::groups::Side::Right,
                        window,
                        cx,
                    );
                }
            })
        })
        .expect("the window is open");
        cx.run_until_parked();
    }
    // `blame=<path>` opens a file with the blame gutter on; `blame=card:<path>`
    // also opens a commit card.
    if view == "blame" {
        let path = folder.join(query.trim_start_matches("card:"));
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.open_file(path, window, cx);
                shell.blame.gutter = true;
            })
        })
        .expect("the window is open");
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
            cx.update_window(window.into(), |_, _, cx| {
                shell.update(cx, |shell, cx| shell.blame_active(true, cx))
            })
            .expect("the window is open");
        }
        // The caret on line 13, and the card of line 16 open.
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| {
                if let Some(id) = shell.active_doc() {
                    let state = shell.editors.read(cx).doc(id).map(|d| d.state.clone());
                    if let Some(state) = state {
                        state.update(cx, |s, cx| {
                            s.set_cursor_position(
                                gpui_kit::component::input::Position::new(12, 0),
                                window,
                                cx,
                            )
                        });
                    }
                    if query.contains("card") {
                        shell.blame.card = Some(crate::blame_view::Card {
                            doc: id,
                            line: 15,
                            at: gpui_kit::point(gpui_kit::px(330.), gpui_kit::px(440.)),
                        });
                    }
                }
            })
        })
        .expect("the window is open");
        for _ in 0..3 {
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "open" {
        let path = folder.join(query);
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_file_preview(path, window, cx))
        })
        .expect("the window is open");
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    // `changes=split` (or `changes=unified`) opens the first repository's
    // Changes as one diff, in that mode.
    if view == "changes" && matches!(query, "split" | "unified") {
        let mode = if query == "split" {
            crate::diff_view::DiffMode::Split
        } else {
            crate::diff_view::DiffMode::Unified
        };
        cx.update_window(window.into(), |_, _, cx| {
            shell.update(cx, |shell, cx| {
                shell.diffs.update(cx, |d, cx| d.set_mode(mode, cx));
                shell.open_diff(
                    git_panel::OpenDiff {
                        repo: 0,
                        path: None,
                        side: coris_git::DiffSide::Unstaged,
                    },
                    cx,
                );
            })
        })
        .expect("the window is open");
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "terminal" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.show_terminal(window, cx))
        })
        .expect("the window is open");
        let pane = cx.update(|cx| {
            shell
                .read(cx)
                .terminals
                .active_tab()
                .map(|t| t.pane.clone())
        });
        if let Some(pane) = pane {
            let cmd = if query.is_empty() {
                "ls -la; echo; printf '\\033[31mred\\033[32m green\\033[34m blue\\033[0m\\n'\r"
            } else {
                query
            };
            cx.update(|cx| pane.update(cx, |p, _| p.terminal.text(cmd)));
        }
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
            cx.advance_clock(std::time::Duration::from_millis(100));
        }
    }
    if view == "new-session" {
        cx.update_window(window.into(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_new_session(window, cx))
        })
        .expect("the window is open");
    }
    // `chat` stops at the demo's edit permission; `chat=review` allows each
    // request and opens the turn's review.
    if view == "chat" {
        let folder = folder.canonicalize().expect("the folder exists");
        let id = cx
            .update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| {
                    let composer = shell.new_composer("Fake", window, cx);
                    let start = crate::agent_sessions::StartSession {
                        agent_id: "fake".into(),
                        folder: folder.clone(),
                        workdir: coris_agent::SessionWorkdir::Project(folder),
                        run_mode: coris_agent::RunMode::Chat,
                        task: "Tidy up the README".into(),
                        attachments: Vec::new(),
                    };
                    shell
                        .agents
                        .update(cx, |a, cx| a.start(start, composer, cx))
                })
            })
            .expect("the window is open")
            .expect("the fake agent starts");
        let agents = cx.update(|cx| shell.read(cx).agents.clone());
        let pending = |cx: &mut VisualTestAppContext| {
            cx.update(|cx| {
                agents.read(cx).session(&id).and_then(|s| {
                    let p = s.conversation.oldest_pending()?;
                    Some((p.id, p.options.first()?.id.clone()))
                })
            })
        };
        let mut waited = 0;
        while pending(&mut cx).is_none() && waited < 100 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            cx.run_until_parked();
            waited += 1;
        }
        // `chat=model`, `chat=mode` and `chat=context` open that popup; the
        // context shown is the agent fixture's, as the demo reports none.
        // `chat=history` opens the session history.
        let popup = match query {
            "model" => Some(crate::composer::ComposerMenu::Model),
            "mode" => Some(crate::composer::ComposerMenu::Mode),
            "context" => Some(crate::composer::ComposerMenu::Context),
            "more" => Some(crate::composer::ComposerMenu::Session),
            "subagents" => Some(crate::composer::ComposerMenu::AgentMap),
            _ => None,
        };
        // `chat=subagents` adds two sub-agents and opens the Agent map;
        // `chat=subagent` opens the running one's transcript (`049`).
        if query.starts_with("subagent") {
            use coris_agent::{
                SubagentPatch, SubagentState, ToolCallFields, ToolKind, ToolStatus, Update,
            };
            let child = |id: &str, task: &str, state| {
                Update::Subagent(Box::new(SubagentPatch {
                    id: id.into(),
                    task: Some(task.into()),
                    kind: Some("Explore".into()),
                    state: Some(state),
                    cancel: Some(true),
                    ..SubagentPatch::default()
                }))
            };
            let mut updates = vec![
                child(
                    "c1",
                    "Find every caller of create_refund",
                    SubagentState::Running,
                ),
                Update::SubagentPrompt {
                    id: "c1".into(),
                    text: "Find every place that calls create_refund or builds a Refund. \
                           List file, line and what it passes."
                        .into(),
                },
            ];
            for (n, (kind, title, done)) in [
                (ToolKind::Search, "Grep create_refund", true),
                (ToolKind::Read, "Read src/routes/orders.rs", true),
                (ToolKind::Read, "Read src/payments/provider.rs", true),
                (ToolKind::Read, "Read src/payments/refund.rs", true),
                (ToolKind::Read, "Read src/jobs/settle.rs", false),
            ]
            .into_iter()
            .enumerate()
            {
                updates.push(Update::ToolCall(ToolCallFields {
                    id: format!("s{n}"),
                    kind: Some(kind),
                    title: Some(title.into()),
                    status: Some(if done {
                        ToolStatus::Completed
                    } else {
                        ToolStatus::Running
                    }),
                    parent: Some("c1".into()),
                    ..ToolCallFields::default()
                }));
            }
            updates.push(child(
                "c2",
                "List tests that touch orders",
                SubagentState::Running,
            ));
            updates.push(Update::SubagentReturned {
                id: "c2".into(),
                text: "3 test files cover orders. None covers partial refunds.".into(),
            });
            updates.push(child(
                "c2",
                "List tests that touch orders",
                SubagentState::Done,
            ));
            cx.update(|cx| {
                agents.update(cx, |a, cx| {
                    if let Some(s) = a.session_mut(&id) {
                        for update in updates {
                            s.conversation.apply(update);
                        }
                        s.list.reset(s.conversation.entries().len() + 1);
                    }
                    if query == "subagent" {
                        a.open_subagent(&id, "c1", cx);
                    }
                })
            });
        }
        // `chat=queue` queues two messages and fills the context to 90%.
        if query == "queue" {
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id) {
                        for text in ["Also update the changelog", "Then run the tests"] {
                            s.info.queue.push(
                                coris_agent::OutgoingMessage {
                                    text: text.into(),
                                    ..Default::default()
                                },
                                coris_agent::QueueKind::AfterTurn,
                            );
                        }
                        s.info.usage.context = Some((180_000, 200_000));
                    }
                })
            });
        }
        if query == "context" {
            let report = coris_agent::context_report(include_str!(
                "../../coris_agent/tests/fixtures/context.md"
            ))
            .ok();
            cx.update(|cx| {
                agents.update(cx, |a, _| {
                    if let Some(s) = a.session_mut(&id) {
                        s.info.usage.context = Some((48_200, 200_000));
                        s.context = Some(crate::agent_sessions::ContextState {
                            open: vec![crate::agent_sessions::ContextGroup::Mcp],
                            loading: false,
                            busy: false,
                            result: report.map(crate::agent_sessions::ContextResult::Report),
                            at: Some(0),
                        });
                    }
                })
            });
        }
        // `chat=agents` opens the fake agent's usage popover.
        if query == "agents" {
            cx.update(|cx| shell.update(cx, |shell, cx| shell.toggle_agent_usage("fake", cx)));
        }
        // `chat=long` fills the composer past its height cap.
        if query == "long" {
            let composer = cx.update(|cx| agents.read(cx).session(&id).map(|s| s.composer.clone()));
            if let Some(composer) = composer {
                let text = (1..=60)
                    .map(|n| format!("line {n}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                cx.update_window(window.into(), |_, window, cx| {
                    composer.update(cx, |c, cx| c.set_value(text, window, cx))
                })
                .expect("the window is open");
            }
        }
        if query == "history" {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| shell.toggle_history(window, cx))
            })
            .expect("the window is open");
        }
        if let Some(popup) = popup {
            cx.update(|cx| {
                shell.update(cx, |shell, cx| shell.toggle_composer_menu(&id, popup, cx))
            });
        }
        if query == "review" {
            let summary = |cx: &mut VisualTestAppContext| {
                cx.update(|cx| {
                    agents.read(cx).session(&id).and_then(|s| {
                        s.conversation
                            .entries()
                            .iter()
                            .position(|e| matches!(e, coris_agent::Entry::TurnSummary { .. }))
                    })
                })
            };
            let mut waited = 0;
            while summary(&mut cx).is_none() && waited < 200 {
                if let Some((request, option)) = pending(&mut cx) {
                    cx.update(|cx| agents.read(cx).decide(&id, request, &option));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
                cx.run_until_parked();
                waited += 1;
            }
            if let Some(ix) = summary(&mut cx) {
                cx.update(|cx| shell.update(cx, |shell, cx| shell.toggle_entry(&id, ix, cx)));
            }
        }
    }
    for _ in 0..20 {
        cx.run_until_parked();
        cx.advance_clock(std::time::Duration::from_millis(100));
    }
    cx.update_window(window.into(), |_, window, _| window.refresh())
        .expect("the window is open");
    cx.run_until_parked();
    let image = cx.capture_screenshot(window.into()).expect("a screenshot");
    image.save(&out).expect("the screenshot is written");
}
