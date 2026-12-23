# Contract: interface

Layout, sizes, colors and wording come from `ChatDetails.dc.html` (cards 1–7 and 9) and `AgentFlow.dc.html` (cards 1, 8 and 9) at `b0b3d17`. New sizes go into `theme.rs`, and colors come from the theme (FR-020). Views render core state and forward actions (constitution I).

## Transcript (`chat.rs`)

- **User message**:
  - It is drawn at 60% opacity while `Sending`, with "Sending…" under it.
  - When `Failed`, it shows "Not sent · <reason>" in `danger` and a Retry button. Retry calls the same send path with the frozen `OutgoingMessage`.
  - Quotes are drawn as block quotes above the text. Attachments are chips or 64 × 48 thumbnails; after a restore an image is a chip only. Mentions are chips inline.
  - A message longer than 6 lines is collapsed with `transcript::collapse`: the first 2 lines at 55%, "Show <N> more lines", then the last line. A click on the bubble expands it, and "Show less" collapses it again. Agent messages are never collapsed.
- **Message toolbar**:
  - It appears while the pointer is over the message or the message has keyboard focus.
  - Under a user message it is right-aligned, under an agent message left-aligned.
  - Buttons are 24 × 22, radius 4, on `elevated`: Copy (`entry_markdown`, then a check for 1.5 s), and Edit, only on a user entry with a `fork_cursor`.
  - The time (hh:mm, local) sits next to it. It is always shown on the last agent message of a turn and on hover elsewhere.
- **Turn header**: "Completed <N> steps in <T> ›" when `steps > 0`. The turn's tool groups are folded under it, and a click shows them.
- **Turn footer**: "<time> · <agent> · <model> · <cost> · <duration>". A part that is missing is left out together with its separator. It replaces 027's bare turn time.
- **Selection menu**: a right-click inside an agent reply's `TextView` with a selection offers Ask in a Side Chat (hidden until `029-side-chat`), Quote and Copy (Ctrl C). A right-click on any other selection offers Copy only.
- **Compaction divider**: "Context compacted · <before> → <after> tokens ⌄". The counts appear only when both are known. It expands to show the summary when there is one. The entries above it are drawn at 70%.
- **Status line** (027): "Sending…" from Send until the turn is accepted, then the 027 text; "Compacting…" while a compaction is `InProgress`.

## Queue (above the composer)

- **Header**: "QUEUED · <n>". When the queue is paused it shows "Resume queue".
- **Row**: the text (edit in place on click), "After this turn" or "Steer: next step" as a chip (the Steer option appears only when the agent steers), a drag handle to reorder, and × to remove. The row being sent cannot be edited.
- **Composer hint during a turn**: "Enter queue", plus "· Alt Enter steer" when the agent steers.
- **Keys during a turn**: Enter queues. Alt Enter steers, or queues when the agent does not steer.

## Composer (`composer.rs`)

- **First row**: attachments as 64 × 48 thumbnails (radius 6) or chips "name size", each with ×. An unsupported image is drawn in the warning color with "not supported by <agent>". An unreadable or missing item is drawn in `danger`. Any of these disables Send.
- **Above the draft**: quotes, each with a blue bar on its left and ×. Quotes stack in the order they were added.
- **"+" menu**: Attach file… (`prompt_for_paths`, several files allowed), Mention (opens the "@" menu at the caret), then the agent's commands as in 027. The 027 Commands button is removed.
- **"@" menu**: opens upward at the caret. It lists the kinds from `mention_kinds`, each with an example. Typing filters across all kinds; Tab narrows to the highlighted kind; ↑ ↓ move; Enter picks; Esc closes and keeps the typed text. A pick becomes a gpui-kit inline token.
- **"/" menu**: the 027 skill list at the caret. Enter or Tab inserts a token in purple `#c678dd` on 15% purple.
- **Paste**: an image becomes an attachment. Text equal to `last_editor_copy` becomes a file-range chip. Any other text stays text.
- **Drop**: while `ExternalPaths` are dragged over the chat, a dashed "Drop files to attach" zone covers the composer; dropping attaches the files.
- **Context full**: when `context_fill` is at least 85, "Context <N>% full" is shown, with "Compact now" when the agent has a `compact` command. The same appears in the usage popover.
- **Typed commands**: "/clear" alone opens the Clear confirmation, and "/compact" alone runs Compact. Neither goes to the agent as typed. With other text, both are sent as typed.

## Session header "⋯" menu

- **Placement**: the last button of the header, after the usage button.
- **Items**: Rename… (F2), Copy transcript, Export as Markdown…, separator, Clear conversation… (Ctrl L), Compact conversation (only with a `compact` command), separator, Archive session.
- **Rename**: the title becomes an `Input`. Enter saves and sets `title_set_by_user`; Esc cancels.
- **Copy transcript**: copies `to_markdown` to the clipboard.
- **Export**: opens `prompt_for_new_path` with "<title>.md" and writes `to_markdown` to the chosen file only.
- **Clear**: a `013-dialogs` confirmation reading "Clear this conversation? <agent> starts again with an empty context. Files, the branch and the worktree are kept.", with Cancel and Clear. It is disabled during a turn.
- **Archive**: 027's Close session.
- **Read-only "(before clear)" session**: the menu offers only Copy transcript, Export and Delete session. The composer is replaced by "Read-only copy from before Clear".

## History (`history.rs`)

- A closed session's row shows an archive icon in the dot's place, labelled "Archived" (tooltip and accessible name), and an Unarchive icon button, which reopens it as today. Icons, not words, so the title keeps the width.
- "(before clear)" rows show the archive icon but not Unarchive.

## Window tests (SC-007)

They use the fake agent and cover:
- the toolbar and Copy check;
- Edit present only with a cursor, and Edit creating a forked session with the draft;
- collapse and expand;
- Quote from a selection, and Copy-only on a user message;
- the image warning blocking Send;
- the "@" and "/" menus producing chips and tokens that delete as one character;
- the queue: Enter queues, one row is sent per turn, Stop pauses, Resume queue, Steer;
- Sending → Sent → Failed with Retry;
- the "⋯" menu with the Clear confirmation and the "(before clear)" history row;
- Rename surviving an agent title;
- the compaction divider.
