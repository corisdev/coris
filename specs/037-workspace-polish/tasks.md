# Tasks: Workspace polish

**Input**: `specs/037-workspace-polish/spec.md`

**Tests**: required by the constitution (II); listed with each task.

## Phase 1: Keys and tabs (US1)

- [X] T001 [US1] Tab and ⇧Tab reach the terminal: bind them to `NoAction` in the terminal context (`crates/coris_ui/src/terminals.rs`); test `tab_reaches_the_program_and_keeps_focus`
- [X] T002 [US1] ⌘W again and again: `close_doc` falls back to the neighbouring tab, and `focus_center` gives focus back after a close (`crates/coris_ui/src/editing.rs`, `lib.rs`); test `close_tab_again_and_again_closes_every_tab`
- [X] T003 [US1] ⌘⇧F in an input runs Find in Workspace and shows a hidden sidebar; replace in the file moves to ⌘⌥F (`crates/coris_ui/src/searching.rs`); test `find_in_workspace_from_a_file_shows_the_search`
- [X] T004 [US1] A middle click closes a file, diff or merge tab (`crates/coris_ui/src/chat.rs`); test `a_middle_click_closes_a_file_tab`
- [X] T005 [US1] Settings opens on General (`crates/coris_ui/src/settings_view.rs`); its tests updated

## Phase 2: Folders and the Explorer (US2)

- [X] T006 [US2] Add Folder picks several folders (`crates/coris_ui/src/workspace_actions.rs`); test `several_folders_picked_at_once_are_all_added`
- [X] T007 [US2] No LSP chip on the workspace folder rows (`crates/coris_ui/src/files.rs`)
- [X] T008 [US2] Rename, move to Trash and reveal in `crates/coris_project/src/entries.rs` (`trash` crate, docs/ARCHITECTURE.md), with unit tests
- [X] T009 [US2] The Explorer right-click menu on files, folders, workspace folders and empty space; inline rename; delete asks first; the "…" button removed (`crates/coris_ui/src/files.rs`, `workspace_actions.rs`, `terminals.rs`); window tests in `files.rs`

## Phase 3: The chat (US3)

- [X] T010 [US3] The session row menu floats at the pointer (`crates/coris_ui/src/sessions.rs`, `lib.rs`); test `the_row_menu_floats_over_the_rows_below`
- [X] T011 [US3] A scrollbar on the transcript; the column at most 960 px (`crates/coris_ui/src/chat.rs`, `theme.rs`)
- [X] T012 [US3] Quote goes into the composer at the caret: `coris_agent::quote_insertion` with unit tests; Quote, Insert as quote, Insert and Ask in a Side Chat use `Shell::quote_into`; the quote rows above the composer removed (`crates/coris_ui/src/agent_sessions*.rs`, `composer.rs`, `chat.rs`); tests updated
- [X] T013 [US3] Sub-agents: `ToolCall.subagent` / `ToolCall.parent` from Claude Code's `_meta.claudeCode` in `acp.rs`; `Conversation::running_subagents`, `calls_of`; the fake agent can send them (`testing.rs`); the composer control and popover (`composer.rs`); tests `claude_codes_agent_calls_read_as_sub_agents`, `running_sub_agents_and_the_calls_they_made_are_listed`, `running_sub_agents_show_in_the_composer`

## Phase 4: Lists in the composer (US4)

- [X] T014 [US4] `crates/coris_agent/src/lists.rs` (`on_space`, `on_newline`, `on_tab`, `to_markdown`) with unit tests; the prompt text sends bullets as "- "
- [X] T015 [US4] The composer applies them on a typed space, ⇧⏎ and Tab (`crates/coris_ui/src/composer.rs`, `chat.rs`, `agent_sessions.rs`); test `the_composer_makes_lists_as_they_are_typed`

## Phase 5: Font sizes (US5)

- [X] T016 [US5] `editor.font_size`, `terminal.font_size`, `chat.font_size` in `coris_settings` (`FontSize`, clamped 8–32) with unit tests
- [X] T017 [US5] Editor, terminal and chat follow them live; a Fonts section with steppers on Settings › General; window tests in `editor.rs`, `terminals.rs`, `agent_sessions.rs`, `general_view.rs`

## Not done here

- The macOS app menu name: from the app bundle, at the release build.
- Managing the language server from the status bar (its item still shows sample text).
