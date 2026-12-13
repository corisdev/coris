# Research: Split view

## R1. Which pane is the "selected" session

- **Decision**: The focused pane's session is `AgentSessions::selected`. `Split` holds only the *other* pane's session and which side has focus. Focusing the other pane swaps the two.
- **Rationale**: The sidebar highlight, the status bar, New session's folder, the history's "This folder" and the chat-elsewhere logic already follow `selected`. Making it mean "the focused pane" gives US2.3 (the focused pane takes the sidebar selection) for free and touches none of them.
- **Alternatives**: Two pane slots in `Shell` and `selected` kept in sync — two sources of truth across entities; `AgentSessions` changes `selected` itself on close, delete and start, which would desync them.

## R2. What a pane shows

- **Decision**: A pane is bound to a session. A chat session (`RunMode::Chat`) shows its chat and composer; a terminal session (`RunMode::Terminal`) shows the terminal tab that runs it. A terminal tab records the session it runs (`TerminalTab.session`). A terminal session without a live terminal tab, and a deleted session, show a short note instead.
- **Rationale**: Matches `Split.dc.html`: the right pane is "Fix flaky cart test · Codex · web · terminal", a session run in a terminal, not a free terminal tab.
- **Alternatives**: Panes bound to any center tab (files, Git Graph) — out of scope in the spec.

## R3. The split and the other tabs

- **Decision**: The split belongs to the Chat tab. With the split open, the tab bar stays one bar for the column (spec Assumptions); choosing Terminal, a file, a diff or Git Graph shows that tab across the column as before, and Chat shows the two panes again. Closing the split is only by "Close split". The right sidebar stays hidden while the split is open unless "Show sidebar" was pressed.
- **Rationale**: The design shows the split under the Chat tab; the spec puts files and Git Graph in panes out of scope.

## R4. The second pane's session

- **Decision**: Split right puts on the right the first session after the selected one in sidebar order that is open (not closed) and not ended; if none, wraps to the start; if still none, the selected session itself. Focus stays on the left pane. With no session at all, both panes show the empty chat ("No session yet").
- **Rationale**: Clarification Q1.

## R5. Key binding

- **Decision**: `ctrl-\` on Linux and macOS, as in the spec (`017-settings-keymap`), bound in the shell context, and to `NoAction` in the `Terminal` context on both platforms, so a focused terminal keeps it for its program (SIGQUIT), as `020` R13 asks of Ctrl bindings. Unlike the Linux-only `KEYS_FOR_PROGRAMS`, Ctrl \ is a program's chord on macOS too, so `split::init` binds it there. The binding works from everywhere but a terminal.
- **Rationale**: Keeps the terminal rule of `020`; the button covers the terminal case.

## R6. Tests

- **Decision**: Window tests in `split.rs` use the fake agent setup of `agent_sessions.rs` tests (`Starter::Fake`, scripted replies) and the existing helpers for opening a shell over a temp folder.
- **Rationale**: Same harness as `027`; no new test support.

## R7. Divider

- **Decision**: No resize (clarification Q3); panes are `flex_1` with a zero basis and one `border` line between.
- **Rationale**: The design has equal panes and no handle.

## R8. Dragging to an edge

- **Decision**: Three things carry a session (`DraggedSession`): the Chat tab (the selected session), the Terminal tab when its active terminal runs a terminal session (a plain shell carries nothing, since a pane shows a session), and a row of the sessions sidebar. Two drop zones, each a quarter of the center column's width, sit on its left and right edges under the tab bar, so a drag that starts in the tab bar does not drop at once; they are transparent and tint on `PRIMARY` while a session is over them. Dropped with no split: the split opens with the session on that side and the selected session on the other (the next running one when the dropped session is the selected one), and the dropped pane takes the focus. Dropped in the split: that side's pane shows the session and takes the focus. The status bar's "Drag a tab to an edge to split" shows in the split.
- **Rationale**: Panes are bound to sessions (R2), so what is dragged is a session. The zones only have drop handlers, so they leave clicks and scrolling to what is under them; GPUI starts a drag after 2 px, so a click on a tab or row still selects.
- **Alternatives**: Zones rendered only while dragging — they must be in the frame when the drop happens; always rendering them avoids depending on a re-render when a drag starts.
