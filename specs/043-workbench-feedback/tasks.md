# Tasks: Workbench feedback

**Input**: `specs/043-workbench-feedback/spec.md`

- [X] T001 Git Graph Fetch: cloud download, corner loader (`crates/coris_ui/src/graph_view.rs`)
- [X] T002 Draft attachments: paste, chips, sent with the first message (`new_session.rs`, `agent_sessions.rs`, `composer.rs`); test `an_image_pastes_into_the_draft_and_goes_with_the_task`
- [X] T003 Warm session for the draft's commands, trusted folders only (`agent_sessions.rs`, `new_session.rs`); test `the_draft_starts_its_agent_early_for_the_commands`
- [X] T004 Explorer auto reveal; folders closed on open (`editing.rs`, `files.rs`, `coris_workspace/src/lib.rs`); tests `opening_a_file_reveals_it_in_the_explorer`, `the_layout_comes_back_when_the_workspace_is_opened_again`
- [X] T005 Menu bar in the title bar on Linux and Windows (`menu_bar.rs`, `title_bar.rs`, `title_menu.rs`, `lib.rs`, `docs/ARCHITECTURE.md`); test `the_menu_bar_opens_the_menus_and_runs_their_items`
