# Tasks: Suggested next message

**Input**: `specs/059-prompt-suggestions/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/acp-prompt-suggestions.md`, `quickstart.md`)

**Tests**: required by the constitution (II). Every task that adds core behavior ships its tests in the same change. Interactive UI (keys, focus, undo, settings switch) gets GPUI window tests with the fake agent. No test runs a real adapter.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 Add `"unstable_prompt_suggestions"` to the `agent-client-protocol` features in `Cargo.toml` `[workspace.dependencies]` (research R1). It is first used in T003, so land them in the same commit

## Phase 2: Foundational (blocks every user story)

- [X] T002 [P] Setting `chat.suggest_next` in `crates/coris_settings/src/lib.rs`: add `suggest_next` to `ChatSettings`, with `Default` set to `true`, and `"chat.suggest_next"` to `USER_ONLY` (data-model.md `ChatSettings::suggest_next`). Tests: default on, read from the user layer, ignored in a workspace or project layer, refused by `write` at a non-user scope
- [X] T003 [P] `NextMessage`, `Moment` and `one_line` in new `crates/coris_agent/src/suggestion.rs`, `mod suggestion` and re-exports in `crates/coris_agent/src/lib.rs` (data-model.md `NextMessage.text`, `NextMessage.dismissed`, "Transitions", "`Moment` and `shown`"; research R4). Tests: a table over every `Moment` field × text held or not × dismissed (FR-007); arrive replaces and lifts dismissal; arrive while queued keeps nothing; withdrawal; spend; dismiss then a new text shows; `one_line` turns `\n`, `\r\n` and `\r` into spaces and keeps the text otherwise
- [X] T004 Read the update in `crates/coris_agent/src/acp.rs`: `AgentUpdate::Suggestion(Option<String>)` from `SessionUpdate::PromptSuggestionsUpdate`, choosing the text with a private function over the update (research R3; contracts/acp-prompt-suggestions.md "How Coris reads it") (depends on T001). Tests, one per row of the contract table: empty list, plain text, a `resource_link` first then text, several text blocks joined, no plain text, blank text
- [X] T005 Driver event in `crates/coris_agent/src/driver.rs`: `SessionEvent::Suggestion(Option<String>)` for a top-level session. Drop it for a child session (`children`), while `replaying`, and for an unknown agent session id rather than buffering it (data-model.md "Events") (depends on T004). Tests in `crates/coris_agent/src/driver/tests.rs`: forwarded after a turn, dropped for a child, dropped during a `session/load` replay
- [X] T006 Fake agent in `crates/coris_agent/src/testing.rs`: `Step::suggest(&[&str])` sends a `prompt_suggestions_update` with one text suggestion per item, and an empty slice withdraws. Record `init:promptSuggestions` in `Script::calls` when `initialize` declares the capability (research R10) (depends on T001). Used by the tests of T005 and every UI task
- [X] T007 `AgentSessions` wiring in `crates/coris_ui/src/agent_sessions.rs`. Add `suggestion: coris_agent::NextMessage` to `SessionView`, not `SessionInfo`, so it is never saved (FR-010, research R9). Add `AgentSessions.suggest: bool` from `chat.suggest_next`, applied by `Shell::apply_settings` in `crates/coris_ui/src/editing.rs`. In `on_session_event`, a `Suggestion` reaches `arrive(text, queue non-empty)` only for a listed session and only while `suggest` is on; side chats, resolvers and the warm session ignore it. Add `AgentSessions::moment(id, composer_empty)` → `Moment` (data-model.md "`Moment` and `shown`") (depends on T002, T003, T005). Window test: after a scripted turn with `Step::suggest`, the session holds the text, and it is not in the saved session

**Checkpoint**: suggestions reach each session's state; nothing is drawn yet.

## Phase 3: User Story 1 — Use the suggestion (P1) 🎯 MVP

**Goal**: the grey line in the empty composer; Tab or a click puts it in, Enter sends what the composer holds.

**Independent test**: the fake agent suggests after its second turn; the line shows; Tab, then Enter, sends exactly that text.

- [X] T008 [US1] Draw the line in `crates/coris_ui/src/composer.rs`, with the chat in `crates/coris_ui/src/chat.rs` supplying `shown(moment)` (research R7). While shown, set the textarea placeholder to "" so `sync_composer_placeholder` in `crates/coris_ui/src/agent_sessions.rs` still owns "Ask <agent>" and the `040` text otherwise. Draw an absolutely placed row over the first line: `one_line(text)` muted and cut with `text_ellipsis`, a tooltip with the whole text, and `keycap("Tab")` at the right with id `composer-suggestion-tab`, which does not shrink. Composer height unchanged (SC-005). Window tests: US1.1 (line, key, same composer height), US1.7 (long text cut, tooltip holds all), US1.8 (under the attachment chips)
- [X] T009 [US1] `UseSuggestion` action in `crates/coris_ui/src/composer.rs`, bound to `tab` in `Suggestion > Input`. Add the `Suggestion` key context to the composer wrapper only while a suggestion is shown. The action calls `TextareaState::insert(text)` with the full text, line breaks included, so the edit is undoable and the cursor lands at the end; it never calls `set_value`. A click on `composer-suggestion-tab` focuses the composer, then does the same (research R6) (depends on T008). Window tests: US1.2 (Tab inserts, nothing sent, cursor at end), US1.3 (click and focus), US1.4 (edit then Enter sends the edited text), US1.6 (undo empties the composer and the line is back), US1.7 (after Tab the composer grows), US1.8 (Tab keeps the chips), and line breaks are kept when inserted
- [X] T010 [US1] Spend on send in `crates/coris_ui/src/agent_sessions.rs`: `send_from`, steer and `send_queued` call `suggestion.spend()` (FR-005) (depends on T007). Window tests: US1.5 (Enter or Send in the empty composer sends nothing and the suggestion stays), and after Send the line does not come back (SC-003)

**Checkpoint**: MVP. Tab and Enter send a suggestion.

## Phase 4: User Story 2 — Ignore or dismiss it (P1)

**Goal**: typing hides it, deleting brings it back, Esc dismisses it until the next one; other keys unchanged.

**Independent test**: type a letter, delete it, press Esc: the line goes, comes back, then stays away until the next suggestion.

- [X] T011 [US2] Esc dismisses in `Shell::chat_key` in `crates/coris_ui/src/chat.rs`. It goes after the popup, sub-agent pane, side chat and waiting-request handling, and applies only to an empty composer whose suggestion is shown; Esc still never stops a turn (research R6) (depends on T008). Window tests: US2.3 (dismissed, "Ask <agent>" back, a new `Step::suggest` shows again), and Esc with the "/" menu open closes the menu only
- [X] T012 [US2] Window tests for the keys left unchanged, in `crates/coris_ui/src/agent_sessions.rs` tests (depends on T009, T011): US2.1 (typing or pasting hides it at once and the typed text is intact, SC-002), US2.2 (deleting all brings it back), US2.4 (no suggestion: Tab as today), US2.5 (Shift Tab switches the mode, the line stays), US2.6 ("/" and "@" open their menus; Tab picks in the menu), and a suggestion starting with "/" opens no menu and runs nothing until the user types

**Checkpoint**: a suggestion never gets in the way.

## Phase 5: User Story 3 — None when it does not fit (P1)

**Goal**: no suggestion while the agent works, a request waits, or after the conversation changes.

**Independent test**: the fake agent suggests in each state below; none shows, and none comes back later.

- [X] T013 [US3] Spend on change in `crates/coris_ui/src/agent_sessions.rs`. `SessionEvent::State(s)` with `s.is_live_turn()`, when the session was not live, spends it. So do `clear` and Start new conversation (`crates/coris_ui/src/chat.rs`) (FR-005; research R4) (depends on T007). Window tests: US3.1 (sent, or a turn the agent starts itself), US3.2 (arrives while messages are queued: dropped, not shown after the queue drains), US3.6 (Clear and Start new conversation)
- [X] T014 [US3] Window tests for the states where nothing shows, in `crates/coris_ui/src/agent_sessions.rs` tests (depends on T008, T013). US3.3: a permission request or a question waits, and the `040` placeholder wins. US3.4: a draft stays untouched, and the line shows once the user empties the composer. US3.5: withdrawal or empty list. US3.7: no suggestion, nothing said. US3.8: two sessions keep their own across switching. Edge cases: a suggestion arriving during the still-live turn shows once it ends; the same session in two editor groups shows the same line; a new session before its first message shows none
- [X] T015 [P] [US3] Side chat in `crates/coris_agent/src/driver.rs` and `crates/coris_agent/src/acp.rs`: the fork of `fork_side` carries `_meta.claudeCode.options.promptSuggestions = false` (FR-009; contracts/acp-prompt-suggestions.md "Session requests"; research R8). The session `_meta` builder (`mcp(launch)` today) takes a `suggest: bool` and merges `promptSuggestions: false` with `disallowedTools` in `options`. Tests: the recorded `mcp:session/fork` meta of a side fork has `false`, an ordinary fork and `session/new` with the setting on have no key, and `disallowedTools` is still there. Window test: a side chat with `Step::suggest` shows no line

**Checkpoint**: no old or misplaced suggestion.

## Phase 6: User Story 4 — Turn it off (P2)

**Goal**: a user-only switch that hides suggestions at once and stops the agent from making the request.

**Independent test**: turn the setting off with a suggestion shown: it disappears. Start a new session: the agent is not asked for suggestions.

- [X] T016 [US4] Declare the capability in `crates/coris_agent/src/acp.rs`, `crates/coris_agent/src/process.rs` and `crates/coris_agent/src/driver.rs`. Add `Spawn::suggestions: bool` and pass it through `drive` to `Conn::initialize(suggest)`, which adds `ClientSessionCapabilities::prompt_suggestions(PromptSuggestionsCapabilities::new())` only when it is true. `in_process` declares; `in_process_with` takes the flag (data-model.md "Events" `Spawn::suggestions`; contracts/acp-prompt-suggestions.md "`initialize`"; research R2) (depends on T006, T015). Tests: `init:promptSuggestions` recorded when on, absent when off
- [X] T017 [US4] `AgentProcess::set_suggestions(bool)` in `crates/coris_agent/src/driver.rs`: a new `AgentCommand` sets the driver's flag, which feeds the `suggest` of T015 for `session/new`, load, resume, fork and Clear's `session/new` (data-model.md "Events" `AgentProcess::set_suggestions`) (depends on T015). Tests: after `set_suggestions(false)` each of the five requests records `promptSuggestions: false`; after `true` none does; a session already open is not touched
- [X] T018 [US4] `AgentSessions::set_suggestions(on)` in `crates/coris_ui/src/agent_sessions.rs`, called from `apply_settings` in `crates/coris_ui/src/editing.rs`. It stores the value, passes it to each new `Spawn`, sends `set_suggestions` to every running process, and spends every session's suggestion when it turns off (research R5) (depends on T007, T016, T017). Window tests: US4.2 (off hides the line at once in two windows), US4.3 (a session started while off sends `false` and the process started while off declares nothing), US4.4 (an open session shows nothing after off), US4.5 (on again: a session reopened in a process that declared shows suggestions)
- [X] T019 [P] [US4] Section "CHAT · USER ONLY" after "NOTIFICATIONS · USER ONLY" in `crates/coris_ui/src/general_view.rs`: `switch_row("suggest-next", "Suggest the next message", "One small extra request after each turn", "chat.suggest_next", s.chat.suggest_next, cx)` (design `SettingsGeneral.dc.html` @ `02430e5`) (depends on T002). Window tests: US4.1 (order, label, hint, on by default, a click saves to the user file), US4.6 (locked at Workspace and folder scope, as in `user_only_sections_lock_at_a_wider_scope`)

**Checkpoint**: all stories done.

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T020 [P] `docs/ARCHITECTURE.md`, Agents section: a "Suggested next message (`059`)" item covering the capability and when it is declared, the `_meta` `promptSuggestions: false` and when it is sent, the plain-text pick, where the state lives, and that it is never saved or logged (FR-012)
- [X] T021 Manual walk-through of `specs/059-prompt-suggestions/quickstart.md` with the real Claude Code adapter, including the visual comparison with `screens/PromptSuggestions.dc.html` cards 1, 3 and 5 and the narrow Split view. Record any adjustment in `plan.md` under "Adjustments found while building"
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T022 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`

## Dependencies

- Setup (T001) → Foundational (T002–T007) → user stories.
- US1 (T008–T010) needs T007. US2 (T011–T012) needs T008 and T009. US3 (T013–T014) needs T007 and T008; T015 needs only T004. US4 needs T015 (the `_meta` builder) and T007; T019 needs only T002.
- US1 is the MVP. US2 and US3 should ship with it, since without them a suggestion could get in the way or be stale. US4 can follow; until it does the setting exists (T002) but has no switch on the page.
- Polish follows all stories.

## Parallel opportunities

- Foundational: T002 (`coris_settings`) and T003 (`suggestion.rs`) together. T004 → T005 is a chain in `coris_agent`, with T006 beside it.
- US3: T015 (core, `acp.rs`/`driver.rs`) can run beside T013 and T014 (UI).
- US4: T019 (`general_view.rs`) can run beside T016–T018.
- Polish: T020 at any time after the design is stable.

## Implementation strategy

1. T001–T007: suggestions reach the session state, with no visible change.
2. T008–T010 (US1): the MVP; check it by hand with the real adapter.
3. T011–T015 (US2, US3): keep it out of the way and never stale; ship US1–US3 together.
4. T016–T019 (US4): the switch and the two ways off.
5. T020–T022: docs, walk-through, gates.
