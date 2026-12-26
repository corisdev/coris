# Tasks: Browser check

**Input**: `specs/088-browser-check/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-012 and FR-013. Every task ships its tests in the same change. The gates use the fake agent only.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 `image` with `jpeg`, `webp`, `gif` in `Cargo.toml` and as a dependency in `crates/coris_agent/Cargo.toml` (research R6)

## Phase 2: Foundational

None. User Story 3 stands alone, and User Stories 1, 2 and 4 follow each other.

## Phase 3: User Story 3 — See what the agent did (P1)

**Goal**: the page's picture in the chat. **Independent test**: the fake agent returns a PNG: it shows at its size, a click opens it large, and it is there after a restart; a broken one shows a line.

- [X] T002 [US3] New `crates/coris_agent/src/pictures.rs`: `ToolPicture`, `LeftOut`, `read`, `line`, `name`, `first_frame`. `ToolPicture.mime`, `.bytes`, `.size`, `.data`, `.left_out` as defined in `data-model.md` "Saved with the transcript" (FR-008, FR-009). Tests: each limit; each kind; broken text and broken head; `Debug` without data; there and back in JSON (depends on T001)
- [X] T003 [US3] `ToolCall.mcp` and `ToolCall.pictures` in `crates/coris_agent/src/conversation.rs`, `McpCall.server`, `.tool`, `.detail` as defined in `data-model.md`, `ToolPicture.at`, the oldest dropped as `Old`, `lost_picture`. Tests: an update without them; `{}` keeps the detail; 101 pictures and more than 50 MB; the dropped one's entry is saved again (depends on T002)
- [X] T004 [US3] The ways in, `contracts/wire.md`, in `crates/coris_agent/src/acp/v1.rs` and `acp/v2.rs`. Tests: each row over both versions; the kind of a permission is unchanged (depends on T003)
- [X] T005 [US3] A picture and an MCP call in the fake agent, `crates/coris_agent/src/testing.rs` and `testing/wire_v2.rs`; the line of a picture in `transcript.rs`; saving in `saved.rs`. Tests: a driver turn over each version; Copy transcript names a picture and holds no data; an older session reads (depends on T004)
- [X] T006 [US3] Ignored test `a_tools_picture_comes_over` in `crates/coris_agent/tests/acp_versions.rs` over both versions. Uses the plan of whoever runs it: run it once here (depends on T004)
- [X] T007 [US3] New `crates/coris_ui/src/tool_pictures.rs` and the row of an MCP call in `chat.rs`: `contracts/ui.md` "Pictures"; server, tool and detail; the line of a lost or left-out picture; at most 16 decoded (US3.1 to 3.5; FR-011; SC-006). Window tests: the independent test; "Show all"; a closed group; the 17th (depends on T005)

**Checkpoint**: US3 can ship.

## Phase 4: User Story 1 — Ask for a check (P1)

**Goal**: from the running app to the request. **Independent test**: with a command on a port and a marked server, a press puts the request in the message box and the agent has got nothing until Enter.

- [X] T008 [P] [US1] `port_answers` and `Ports::command_of` in `crates/coris_project/src/worktree_config.rs` (research R8; FR-003). Tests: both addresses, nothing there, nothing is sent
- [X] T009 [P] [US1] `request`, `to_add`, `requested` in new `crates/coris_agent/src/mcp/browser.rs` (US1.4; FR-002). Tests: empty, draft, twice, changed by hand
- [X] T010 [US1] The chip and its menu in `crates/coris_ui/src/worktree_run.rs`: `RunningCommand.listening`, by working copy, wide and narrow, several (`contracts/ui.md` "Chip"; US1.1 to 1.3, 1.6, 1.7; FR-011). Window tests: each state; the narrow one; two commands; two sessions in one copy; keys (depends on T008)
- [X] T011 [US1] New `crates/coris_ui/src/browser_check.rs`: the press; the command in `menus.rs` and `palette.rs`, which opens the chip's menu when several run and is off when none does (US1.4, 1.5, 1.8; FR-001). Window tests: the independent test; a draft; twice; off without an app; a turn that runs queues it (depends on T009, T010)

## Phase 5: User Story 2 — Give the agent a browser (P1)

**Goal**: a new user gets there without typing a command. **Independent test**: without a server: "Check in Browser", "Add Browser…", "Trust and add": one entry, "Servers changed", the request before and after the reload.

- [X] T012 [P] [US2] `mcp_browser` in `crates/coris_workspace/src/state.rs`, schema 17 (`data-model.md` "Kept on this computer"; FR-004). Tests: marked, forgotten with the trust, a database of version 16
- [X] T013 [P] [US2] `NAME`, `COMMAND`, `warning`, `find`, `offer` in `crates/coris_agent/src/mcp/browser.rs`, `AddKind::Browser` in `mcp.rs`, `caps.mcp_stdio` (research R5, R9; FR-006). Tests: each option in both forms and each variable; each row of the offer; off, broken and with its tools unticked (depends on T009)
- [X] T014 [US2] "Browser" in Add server: `crates/coris_ui/src/mcp_popover.rs`, `palette.rs`, `mcp_view.rs`; the line and the warning in `dialog.rs`; the installed one shown instead of a second (`contracts/ui.md` "Add server"; US2.2 to 2.5; FR-005). Window tests: both forms; installed; the warning; Cancel writes nothing (depends on T012, T013)
- [X] T015 [US2] The offer, "Use one I have…" and its list in `crates/coris_ui/src/browser_check.rs` (US2.1, 2.6, 2.7; FR-010). Window tests: the independent test; each answer; a changed command is no browser any more; Enter during the reload (depends on T011, T014)

**Checkpoint**: US1 and US2 ship together.

## Phase 6: User Story 4 — When it does not work (P2)

**Independent test**: stop the app before sending: "web is not running" with Run, and the message can still be sent. End it during the turn: a line with its code.

- [X] T016 [P] [US4] `looks_at` and `refused_port` in `crates/coris_agent/src/mcp/browser.rs` (research R4). Tests: Chromium's, Firefox's and the escaped text; another port; an earlier turn
- [X] T017 [US4] The lines in `crates/coris_ui/src/browser_check.rs`: not trusted, failed to start, not running, ended, silent (`data-model.md` "Kept while the window is open"; US4.1 to 4.6). Window tests: each, its buttons, and that nothing starts by itself (depends on T015, T016)

## Phase 7: Polish

- [X] T018 [P] Documents (FR-014): `docs/ARCHITECTURE.md`, `specs/065`, `051`, `027`, the site's pages on worktrees and MCP servers
- [X] T019 Views in `crates/coris_ui/src/visual.rs` and `examples/shot.rs`; compare with cards 1 to 11 (depends on T017)
- [X] T020 The gates of SC-001 (depends on all)
- [ ] T021 By hand: `quickstart.md` 1 to 4, Codex among them (SC-004)

## Dependencies

US3 needs only T001. US1 → US2 → US4. T008, T009 and T012 can go beside each other and beside US3.
