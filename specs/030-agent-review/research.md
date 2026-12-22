# Research: Supervise the agent's work (030)

Every question the spec left open was answered on 2026-12-22 (spec, Clarifications). The decisions
below say how each part is built on what `027`, `011`, `021` and `028` left in the code.

## R1. Where a followed location comes from

- **Decision**: Keep the line of ACP's `ToolCallLocation`. It is 1-based (schema 1.25, `line:
  Option<u32>`); today `acp.rs` (`tool_fields`) keeps only the path. `ToolCall` and
  `ToolCallFields` gain `line: Option<u32>`, the line of the first location, with
  `#[serde(default)]` so saved transcripts still load. An edit without a line goes to the first
  line its first `ProposedDiff` changes (`coris_git::diff_texts`, first hunk's first added or
  removed line). A location without either opens at the top.
- **Rationale**: Following needs one place per tool call, and agents report the first location
  first. A single field leaves `locations: Vec<PathBuf>` and all its readers (`targets()`, the
  group line) unchanged. ACP types stay in `acp.rs` (constitution V).
- **Alternatives**: `locations: Vec<Location { path, line }>`. It touches every reader and the
  saved format for no use beyond the first entry.

## R2. Follow state and its rules live in `coris_agent`

- **Decision**: A new module `coris_agent::follow` holds `Follow` (pause, latest target, last
  move) and a pure `follow::target(call, workdir) -> Option<FollowTarget>`. It accepts Read,
  Edit, Create and Delete calls with a location inside `workdir`; a missing file is checked by
  the UI when it opens, which then skips it (edge case). The 250 ms limit is
  `Follow::due(now: Instant) -> Option<FollowTarget>`. It returns the latest target at most once
  per 250 ms, so the editor always ends on the latest place. The on/off flag is
  `SessionInfo::follow: bool` (`#[serde(default)]`), so it is saved and restored with the session
  (FR-001). Pause and the latest target are not saved.
- **Rationale**: These are the decisions of User Story 1 (which calls, which directory, when to
  move, pause and resume). Constitution I and II put them in the core crate with unit tests, as
  `queue.rs` and `suggestion.rs` do. `SessionInfo` already carries saved per-session flags
  (`done`, `queue`).
- **Alternatives**: Keeping the state on `SessionView` in `coris_ui`. That would leave logic in a
  view and untested without a window.

## R3. Where the followed file opens (clarification 1)

- **Decision**: The file opens in the editor group right of the chat's group (`011` User Story
  4, `coris_workspace::groups`). If the chat's group is the only one, following splits right
  once (`Side::Right`), and that group stays after following ends. The chat stays in the main
  group (`groups_view::movable` already keeps Chat there). A new `Shell::follow_to(target)` opens
  the file with `Editors::open` and `set_pending(line)`, then selects the tab inside the target
  group. It does not call `select_doc`, which would focus the editor and reveal the file in the
  Explorer. Composer focus is never touched (FR-003, SC-002).
- **Rationale**: This is what the user chose. Groups and moving File tabs between them already
  exist; `open_file_at(.., select: false)` shows that an open without focus works.
- **Alternatives**: Replacing the chat in the center. Rejected by the user.

## R4. The preview tab

- **Decision**: A `preview: bool` on the editor document, next to `pinned` (`coris_ui/src/editor.rs`).
  There is at most one preview tab per window, and only following makes one. The next followed
  file reuses its slot: the previous preview doc is closed unless it is modified. The first edit
  the user makes clears the flag, so the tab becomes normal (US1.7). A file already open in a
  normal tab is selected instead. A preview tab's title is drawn in italic, as VS Code does. It
  is saved with the layout as a normal tab.
- **Rationale**: Tab state is UI state, kept where `pinned` already lives. `018` decided that
  there is no preview tab; this adds one used only by following, as the spec states.
- **Alternatives**: Adding a preview tab for every single-click open. That is out of scope (`018`).

## R5. Pausing on the user's own scroll, click or typing

- **Decision**: The followed editor reports user scrolls, mouse downs and edits as an
  `EditorEvent` to the Shell. The Shell calls `Follow::pause()`. Scrolls that following causes
  itself go through `set_pending`, which sends no such event. A click on the bar ("Paused, click
  to resume") calls `Follow::resume()`, which returns the latest target to show at once.
- **Rationale**: The editor already tells user input apart from moves made by the code (the
  `set_pending` path for `058`).

## R6. Ctrl Enter: send and follow

- **Decision**: A new composer action `SendAndFollow`, bound to `ctrl-enter` in `"Composer >
  Input"` on every platform. It turns following on, then sends the composer through the same
  `send_from` path. It is listed in the Keymap settings as "Send and follow". On macOS
  `ctrl-enter` is unbound today. On Linux, gpui-base binds `ctrl-enter` to the input's secondary
  Enter, which only sends. Coris's binding is added later and in a more specific context, so it
  wins, and the key still sends. A window test checks this on both platforms (per `cfg`).
- **Alternatives**: `cmd-enter` on macOS. Rejected: it already sends, and the design draws
  Ctrl.

## R7. The Review diff tab

- **Decision**: A new key `DiffKey::Review { root, session: SessionId }` in `diff_view.rs`, with
  side `Proposed`. Its rows come from a new `ReviewStore::changes() -> Vec<ReviewChange>`. The
  list covers the whole session, in file order and then line order, with undecided, kept and
  rejected changes; decided ones are drawn collapsed. Each change is a block:
  - Header: "<file> · @@ <line>,<count>" with Reject and Keep, or "Kept" / "Rejected" with Undo.
  - Lines: the hunk's lines, drawn by the existing unified row code, with comments (R12).

  The tab is movable between groups like other diff tabs and is not saved with the layout. It
  re-reads the store when `ReviewStore::revision()` changes. The focused change is
  `DiffTab::current`, drawn with its existing `primary` bar as the spec's outline.
  Session › Review Changes and the chat bar's "Review diff" open or select it for the session.
- **Rationale**: Diff tabs already give one tab per key, group moves, unified rendering, the
  focused change and the toolbar. One more key reuses all of that. A separate view would copy it.
- **Alternatives**:
  - `DiffKey::Texts` per file. It cannot hold decisions or cover several files.
  - A new `CenterTab::Review`. It duplicates the diff tab.

## R8. Undo of Keep and Reject

- **Decision**: `ReviewStore::undo(turn, path, hunk, current) -> Result<Option<Option<String>>,
  NoLongerApplies>`.
  - Undoing a kept hunk sets it back to `Pending` and writes nothing (`Ok(None)`).
  - Undoing a rejected hunk re-applies it forward with `apply_hunk`, the mirror of
    `reverse_hunk`: the hunk's old-side lines, found in `current` nearest the agent's place, are
    replaced by its new-side lines.
  - When every hunk of the file was rejected and `current` equals `before`, the result is
    `after`. This covers a created file deleted on Reject (`current == None`), which comes back
    with the agent's text.
  - When the lines are not found, the result is `NoLongerApplies` and states stay as they were.

  The UI writes the result the way `reject_review` already does: through the open buffer, else
  to disk; `None` deletes the file.
- **Rationale**: The store already keeps `before` and `after` per turn and file, so Undo needs
  no new saved data (SC-004 is a store test over created, modified and deleted files).

## R9. Changes stay undecided across turns (clarification 3)

- **Decision**: Remove the `close_turn` loop on `SessionEvent::TurnStarted`
  (`agent_sessions.rs`). `close_turn` stays for Clear Conversation. A later turn that edits the
  same lines records its own hunks against the text it found. Rejecting the earlier turn's hunk
  then reports "no longer applies", as `027` scenario 6 already says.
- **Rationale**: This is what the user chose. With it, the Review diff and the chat bar cover the
  whole session.

## R10. The chat's files-changed bar

- **Decision**: One bar per session, under the last turn summary that has changes.
  - It reads "<n> files changed +a −r" from a new `ReviewStore::undecided() -> ChangeTally`,
    which counts pending hunks only, and offers "Show changes · Review diff".
  - It is hidden when nothing is undecided.
  - Earlier summaries no longer draw a bar.
  - 027's inline Review, Keep all and Reject all in the summary are replaced by the Review diff.
    `SessionView::review_outcome` goes, since it only fed the old bar.

  The sidebar's "+a −r" keeps using `tally()`: what the agent changed and the user did not
  reject.
- **Rationale**: FR-013 and the design's Main screen ("Show changes · Review diff").
  Session-wide counts make a per-turn bar misleading.
- **Alternatives**: Keeping 027's inline review beside the link. That would give two places
  with different scopes for the same decisions.

## R11. Keys in the Review diff (clarification 2)

- **Decision**:
  - The existing `agent::KeepAgentHunk` and `agent::RejectAgentHunk`, with the same constants
    (`KEEP_KEY` ⌘Y / Ctrl Shift Y, `REJECT_KEY` ⌥⌘N / Ctrl Alt N), are also bound in the diff
    tab's key context. In a Review tab they act on the focused change and move to the next
    undecided one; elsewhere they propagate to the Shell's editor handlers as today.
  - New `NextAgentChange` and `PreviousAgentChange` actions are bound to `alt-down` and `alt-up`
    in the same context and listed in the Keymap settings.
  - The diff tab gets a `FocusHandle` and the key context `DiffView`; a click in the tab or
    opening a Review tab focuses it. `KeepAgentHunk`, `RejectAgentHunk`, `NextAgentChange` and
    `PreviousAgentChange` are bound in `DiffView`; other diff tabs propagate the first two to
    `Shell`. Today the diff tab has neither a focus handle nor a key context.
  - The order of moves is a pure helper, `ReviewStore::next_undecided(after, forward)`.
- **Rationale**: One pair of bindings for both places, as the user chose (FR-012 through
  `017`).

## R12. Line comments live in `coris_agent::comments`

- **Decision**: A new module with `Comment` and `Comments` (per session):
  - add, edit and delete drafts, and discard all;
  - `message() -> String`, the text sent (contract `comment-message.md`);
  - `mark_sent()`;
  - `shown(path, side, lines_now) -> Vec<&Comment>`: drafts always, and sent comments while
    their quoted text still equals the current text of their lines.

  `SavedSession` gains `#[serde(default)] comments: Comments` and saves it like `review` (US2.9).
  A draft keeps the code it quoted when written (edge case). A comment on a removed line uses the
  old side and is named "removed line <n>".
- **Rationale**: The rules (what is sent, in which order, when a sent comment goes away) are
  testable without a window (constitution I, II).

## R13. Which session a diff belongs to

- **Decision**:
  - A Review tab belongs to its session.
  - A `021` diff (`DiffKey::File` or `Group`) belongs to the one session whose
    `workdir.dir()` equals the diff's root, both canonicalized. This is
    `coris_agent::owner_of(root, sessions)` over `SessionInfo`s.
  - When none or several match, there is no comment button (edge case: a folder shared by
    sessions without worktrees).
  - Commit, Compare and Texts diffs never take comments (Out of scope).
- **Rationale**: `diff_add_to_chat` uses the selected session, which is wrong for a diff of
  another session's worktree.

## R14. Gutter button and dragging a range

- **Decision**: In a diff that takes comments, each unified line row adds a comment icon in its
  line-number gutter. The icon is shown on row hover, like the hunk header's actions. A mouse
  down on a line number starts a range and a move over other numbers of the same file and side
  extends it. The release opens the comment field under the last line, with Cancel and Comment.
  The field is a `TextareaState`. Cards ("You", "line <n>" / "lines <a>–<b>", Edit · Delete,
  text) are drawn as extra rows after their last line. The foot bar ("<n> comments in <m>
  files", Discard, "Send to <agent>") shows in every diff that belongs to a session with drafts.
  - Discard asks with `dialog::destructive` ("Discard <n> comments?", confirm "Discard").
- **Split mode**: A comment is placed by side and line number, so cards show in split mode
  under the matching half. The button is shown only in unified mode, to keep the first version
  small.

## R15. Sending comments

- **Decision**: "Send to <agent>" builds `OutgoingMessage { text: comments.message(), .. }` and
  calls `AgentSessions::send_message(id, message, steer: false)`:
  - while idle it reconnects an ended session and sends;
  - during a turn it joins the `028` queue (US2.7).

  `mark_sent` runs once the message is accepted or queued. The text is an ordinary user message,
  with nothing else added (FR-007).

## R16. Menus and the status line

- **Decision**:
  - `menu::FollowAgent` becomes a Toggle item checked from the selected session's
    `info.follow`. It gets its handler in `menus.rs`, as `OpenSideChat` does.
  - `menu::ReviewChanges` opens the Review diff of the selected session. It is enabled when that
    session has a recorded change.
  - The status line (`chat.rs` `status_line`) adds the crosshair button `chat-follow`, drawn in
    `agent` with an `agent` outline while on.
  - The bar on the editor follows the editor's existing `agent-hunk-bar`, with id `follow-bar`
    and the spec's text. The verb comes from `ToolKind::verb_ing()`.

## R17. Which session moves the editor

- **Decision**: Only the session shown in the focused chat pane (the selected session of the
  focused `split.rs` pane) moves the editor. Other sessions' targets are kept in their `Follow`,
  so returning to a session jumps to its latest place if following is still on.
- **Rationale**: Edge cases "switches the chat" and "two sessions follow at once".

## R18. Decisions survive a second write in the same turn

- **Decision**: `ReviewStore::record` today resets every hunk of the file to `Pending` when the
  agent writes it again in the same turn. It now carries a state over when the new diff has a
  hunk with the same removed and added lines as an old hunk, matched in order. Other hunks start
  `Pending`. A rejected hunk usually disappears from the new diff, because the agent writes over
  a file that no longer has it.
- **Rationale**: The Review diff can be open while a turn runs, so the user may decide a change
  before the agent writes the file again; resetting would lose that decision and its Undo.
- **Alternatives**: Keeping the reset and documenting it. Rejected: a decision silently undone is
  worse than the small matching rule.
