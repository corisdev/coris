# Contract: UI (012)

Tokens are from `crates/coris_ui/src/theme.rs`; sizes are from `Main.dc.html` @ `7c0beff`.

## Terminal bar (`terminals.rs`)

- Height 30 (unchanged).
- When the active chip is bound to a chat session, the right side shows "Same session as Chat,
  shown as the raw CLI" in `MUTED`, `TEXT_SM`, before `+`.
- The fallback messages of `cli-handoff.md` go in the same slot.

| Test id | Element |
|---|---|
| `terminal-legend` | the legend or the fallback message |
| `terminal-chip-{id}` | a chip (existing) |

## Composer while in terminal (`composer.rs`)

- The textarea is disabled and the send button is dimmed.
- The hint reads "Continuing in Terminal".
- A ghost button "Show Terminal" (`composer-show-terminal`) selects the Terminal tab.

## Path bar legend (`editor.rs`)

- After the `flex_1` spacer, before the match counter: "Green bar: lines the agent added" in
  `MUTED`, `TEXT_SM` (`path-bar-agent-legend`).
- It shows only when the file has at least one marked row.

## Agent line bar

- A gutter decoration strip of `AGENT_LINE_BAR_WIDTH` (3), in `SUCCESS`, on each marked row, at the
  outer edge of the gutter.

## File tab (`chat.rs::file_tab`)

- After the label: the status letter (`tab-status-{id}`) in `kind_color(kind)`, `TEXT_SM`, before
  the unsaved dot and the close mark.

## Composer agent menu (`composer.rs`)

- The agent control (`composer-agent`) becomes clickable and toggles `ComposerMenu::Agent`. A side
  chat keeps the static control.
- The menu (`composer-agent-menu`) is 260 wide on `PANEL`, opens above the control, and has an
  "AGENT" heading.
- One 32-high row per agent (`composer-agent-{id}`):
  - a `SUCCESS` check on the session's agent;
  - the name in `FOREGROUND_BRIGHT`;
  - "chat + terminal", "chat" or "terminal" in `MUTED`;
  - a missing agent is `SUBTLE`, reads "Not installed", and cannot be picked.
- Below a `BORDER` divider: "Add Agent…" (`composer-add-agent`) opens Settings › Agents.
- Esc or a click outside closes the menu.
