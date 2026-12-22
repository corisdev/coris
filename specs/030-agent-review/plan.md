# Implementation Plan: Supervise the agent's work: follow, line comments, per-change decisions

**Branch**: `feat/030-agent-review` (planned on `agent/speckit-plan-030-agent-review`) | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/030-agent-review/spec.md`

**Design reference**: `corisdev/coris-design` @ `dae88b2`: `screens/AgentFlow.dc.html` (cards 2,
3, 4), `screens/Main.dc.html`, `screens/MenuBar.dc.html`. Later commits to `AgentFlow.dc.html`
(`aaf2139`, `3f880c2`) only rename the app and switch icons.

## Summary

**Follow (User Story 1).**
- `acp.rs` keeps the 1-based line of the first ACP tool-call location (`ToolCall::line`).
- A pure `coris_agent::follow` decides which calls are followed and moves at most every 250 ms.
  Its state is pause, the latest place, and a per-session on/off flag saved in `SessionInfo`.
- The UI opens each place in a preview tab of the editor group right of the chat, splitting
  once when needed. It marks the line, draws a bar on the editor, and never takes the composer's
  focus.
- Ctrl Enter sends and follows. The status line and Session › Follow the Agent toggle it.

**Review (User Story 3).**
- A new `DiffKey::Review { session }` diff tab lists every hunk of the session's `ReviewStore`.
  Each has Keep and Reject, Keep all and Reject all, and Undo on decided blocks.
- Keyboard: Alt ↓ / Alt ↑, plus 027's keep and reject keys.
- `ReviewStore` gains `changes`, `undo` (re-applying a rejected hunk), `undecided` and
  `next_undecided`.
- Changes stay undecided across turns: the automatic keep on `TurnStarted` is removed.
- The chat shows one session-wide bar, "N files changed · Show changes · Review diff", that
  counts only undecided changes.

**Comments (User Story 2).**
- A pure `coris_agent::comments` keeps drafts and sent comments per session, saved with it, and
  builds the one message that "Send to <agent>" sends through the normal send path (queued
  during a turn by `028`).
- The Review diff, and a `021` diff owned by one session, get a gutter button, range drag,
  cards and a foot bar.

Nothing stages or commits.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `agent-client-protocol` 5.9 (schema 1.25:
`ToolCallLocation::line`). `coris_git::diff_texts` and `Hunk` for review and comments.
`gpui-kit` 0.13 for the views.

**Storage**: SQLite state database, through `SavedSession` JSON (`027`). New fields, all
`#[serde(default)]`, so no version bump:
- `SessionInfo::follow`
- `SavedSession::comments`
- `ToolCall::line`

Hunk decisions are already saved in `ReviewStore`.

**Testing**: `cargo test`.
- Unit tests in `coris_agent` for `follow`, `comments`, the new `ReviewStore` calls, `owner_of`,
  and ACP line parsing.
- A `coris_git` temporary-repo test for the unchanged index (SC-006).
- GPUI window tests in `coris_ui` with the scripted fake agent (`testing.rs` `Step::tool(..)
  .locations(..)`, plus a new `.line(n)`) for every interactive scenario ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; keys per platform as in [contracts/ui.md](./contracts/ui.md).

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**:
- A followed place shows within 300 ms of the tool call (SC-002), with at most one editor move
  per 250 ms.
- The Review diff re-reads the store only when `ReviewStore::revision()` changes.

**Constraints**:
- Never take focus from the composer while following.
- Never send anything to the agent for following (FR-005).
- Decisions never touch the git index (FR-011).
- No ACP type outside `acp.rs`.

**Scale/Scope**: a session's changes (tens of hunks) and comments (tens); one preview tab per
window.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | These rules live in `coris_agent`: which calls are followed, throttle and pause; comment storage and the message; owner of a diff; review changes, undo, the undecided tally and moves. Views draw them and forward clicks and keys. |
| II. Core logic is tested | yes | Each new core function has unit tests. Focus, keys, drag and the preview tab have window tests (Testing). |
| III. Untrusted until the user says | yes | Following only opens files inside the session's working directory, read-only from the repository's side, and runs nothing. Comments go out only on the user's "Send". No permission rule changes. |
| IV. No credentials | yes | Nothing new is stored but comment text and flags. |
| V. Protocols behind our own types | yes | `ToolCallLocation` stays in `acp.rs`; the rest of Coris sees `ToolCall::line: Option<u32>`. `git2` is not used; review uses `coris_git::diff_texts`. |
| VI. Simplicity | yes | No crate, trait or dependency. Two small core modules beside `queue.rs` and `suggestion.rs`. The Review tab is one more `DiffKey`, reusing the diff tab. The keys reuse 027's actions. |

No violation, so there is no Complexity Tracking table.

Post-design re-check: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/030-agent-review/
├── plan.md
├── research.md                 # R1–R17
├── data-model.md               # ToolCall.line, follow, review additions, comments, owner_of
├── quickstart.md               # automated checks, manual walk-through
├── contracts/
│   ├── ui.md                   # actions, keys, ids, labels
│   └── comment-message.md      # the text "Send to <agent>" sends
└── tasks.md                    # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── acp.rs                 # tool_fields: line of the first location → ToolCallFields::line
├── conversation.rs        # ToolCall/ToolCallFields::line (#[serde(default)])
├── follow.rs              # new: FollowTarget, Follow, target(), due(), pause/resume/end_turn + tests
├── comments.rs            # new: Comment, CommentSide, CommentState, Comments, message() + tests
├── review.rs              # changes(), ReviewChange, ChangeRef, undo() + apply_hunk, undecided(),
│                          #   next_undecided(); record keeps decisions on a second write + tests
├── lib.rs                 # mods, re-exports; SessionInfo::follow; owner_of()
├── saved.rs               # SavedSession::comments (#[serde(default)]); from_live takes it
└── testing.rs             # Step::line(n) on tool steps
crates/coris_ui/src/
├── agent_sessions.rs      # SessionView.follow/comments, drop review_outcome; no close_turn on
│                          #   TurnStarted; report targets; restore comments; send_comments;
│                          #   toggle_follow; owner lookup
├── follow_view.rs         # new: Shell::follow_to (group right of chat, split once, preview tab,
│                          #   no focus), the 250 ms timer, pause/resume wiring, the follow bar
├── editor.rs              # doc.preview (italic title, cleared on first edit), followed-line mark,
│                          #   follow-bar slot, user scroll/click/edit event
├── composer.rs            # SendAndFollow on ctrl-enter
├── chat.rs                # status-line crosshair; one session-wide changes-bar (undecided),
│                          #   "Review diff" link; remove inline Review/Keep all/Reject all;
│                          #   keep_change/reject_change/undo_change beside keep_review/reject_review
├── diff_view.rs           # DiffKey::Review; rows from ReviewStore::changes(); change headers with
│                          #   Keep/Reject/Undo; FocusHandle + key context DiffView;
│                          #   Next/PreviousAgentChange and keep/reject keys there; comment gutter,
│                          #   drag, field, cards, foot bar
├── menus.rs               # FollowAgent toggle + check, ReviewChanges handler
├── keymap_view.rs         # "Send and follow", "Next agent change", "Previous agent change"
└── lib.rs                 # Shell wiring: open_review
crates/coris_workspace/src/menu.rs  # "Follow the Agent" becomes a Toggle item
docs/ARCHITECTURE.md       # Agents: following, the Review diff and undo, line comments, no
                           #   automatic keep; coris_agent row: follow, comments
specs/027-agent-sessions/spec.md   # US3a.7: note that 030 replaces it
```

**Structure Decision**: no new crate.
- `follow.rs` and `comments.rs` are small core modules, like `queue.rs`.
- The Review diff is a diff tab key, so groups, rendering and focus come from `021`.
- `follow_view.rs` keeps the follow wiring out of the already long `agent_sessions.rs` and
  `editing.rs`, as `timeline_panel.rs` and `tasks_panel.rs` do.

## Design notes

**Follow flow.** On `SessionEvent::Conversation`, for each appended or changed `Entry::Tool`
that has just started, the UI calls `follow::target(call, workdir)` for a following session,
then `Follow::report`. It calls `due(now)` at once and arms a 250 ms timer while a target is
pending. Only the session of the focused chat pane moves the editor (R17). `Shell::follow_to`:
1. Find the group right of the chat; split right once when none exists.
2. Select an existing normal tab of the path, or reuse the window's preview tab, or open a new
   one.
3. `set_pending(line - 1, 0)`.
4. Set the followed-line mark and the bar.
5. No `select_doc`, no focus.

`TurnEnded` calls `end_turn()`; the bar and the mark go, and tabs stay.

**Review actions.** Keep, Reject and Undo in the Review tab go through `Shell` functions next to
`keep_review` and `reject_review`. They read the current text from the open buffer or the disk,
call the store, write through `editors.write_through` or `fs`, then mark the session dirty.
"No longer applies" shows `027`'s toast. Keep all and Reject all loop over `undecided` changes,
and each block gets its own Undo.

**Chat bar.** `summary_element` draws `changes-bar` only for the last `TurnSummary` with recorded
changes, from `review.undecided()`. It is hidden at zero. The old inline review rows and
`review_outcome` are removed (R10).

**Comments.**
- The diff tab asks the Shell for its owner: the Review session, else `owner_of(root)`.
- With an owner, unified line rows add the gutter icon, and line numbers take a drag.
- Comment calls `Comments::add` with the quoted lines of that side.
- Cards and the foot bar render from `Comments::shown` and `drafts()`.
- Send calls `send_message(owner, OutgoingMessage::text(message), false)`, then `mark_sent`.

## Spec adjustments found while planning

Done in this change:
- The three clarifications were answered and recorded.
- US2.7 now relies on the `028` queue, which is built; the disabled-button fallback is gone.
- The Deviations row for keys now names `027`'s actual keys (⌥⌘N; Reject moved off ⌘N in `035`).
- **Inline review removed.** The chat's turn summary loses 027's inline Review, Keep all and
  Reject all. The single bar links to the Review diff (R10). Those controls covered one turn
  only, which no longer matches session-wide undecided changes. Recorded in the spec's
  "Relation to other specs".
- **Comment button in unified mode only.** Comment cards still show in split mode (R14).
  Recorded in the spec's Assumptions.
- From `/speckit-analyze`: the Review header counts undecided changes; the tab title; edge cases
  for a second write in the same turn (R18) and for two turns changing the same lines.

Decided here and to be carried by the implementation:
- **`027` updated with the implementation.** `027` User Story 3a scenario 7 gets a note that
  `030` replaces it.

## Adjustments found while building

- The Review diff's headers and actions live in a new `coris_ui/src/review_diff.rs`, and line
  comments in `coris_ui/src/diff_comments.rs`, so `diff_view.rs` only calls them per row.
- The open comment field and the drag over line numbers are on `Shell` (`comment_field`,
  `comment_drag`), not on `DiffTab`: only one can exist per window, and saving needs the
  session. The gutter button shows on Unified rows; cards show in both modes.
- R18 carries only the Kept decision over a second write; a rejected hunk is gone from the new
  diff anyway, and its Undo would no longer apply.
- `SavedSession::from_live` does not take the comments; `take_dirty` sets them, as for other
  view state.
- The preview tab flag is `OpenDoc::preview_tab`: `preview` already means a rendered Markdown
  or SVG file. A change that leaves the buffer modified makes it a normal tab; the agent's
  writes through the buffer are saved at once, so they do not.
- The user's input in the followed editor is seen by the file view (mouse down and key down in
  the capture phase, scroll), not by a new editor event. Placing the caret focuses the editor
  in gpui-base, so `follow_to` gives the focus back to what had it.
- `AgentSessions` reports follow targets from conversation changes and emits
  `AgentSessionsEvent::Follow` with the place that is due, taken at once: the Shell handles
  events later, and a short turn would otherwise end (and clear the place) before the editor
  moved. The Shell moves the editor and arms the 250 ms timer for a place that must wait.
- The Ctrl Enter test runs on both platforms as is; no `cfg` split is needed. Two sessions in a
  split are covered by the selected-session test, since the focused pane's session is the
  selected one.
- The US1 and US2 window tests sit with the fake-agent helpers in `agent_sessions.rs`.
