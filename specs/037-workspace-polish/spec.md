# Feature Specification: Workspace polish

**Feature Branch**: `fix/037-workspace-polish` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-14

**Status**: Implemented

**Input**: User feedback, one list: Explorer (no LSP badge, ⌘⇧F always opens Search and ⌘F finds and replaces in the file, a VS Code right-click menu, no "…" button), Terminal (Tab does not work), Agent (the session row menu pushes the rows below it down, a scrollbar in the chat, Quote into the composer at the caret, a wider chat, running sub-agents), the composer turning "-" and "1." into lists with Tab to indent, Workspace (⌘⇧N, ⌘W again and again, a middle click closes a tab, Settings opens on General, several folders added at once), Settings (font sizes for the editor, the terminal and the chat). The macOS menu bar name waits for the release build.

**Design reference**: `shoaldev/shoal-design` @ `a4072bc`. The design draws none of these changes; the Deviations section lists where the app now differs from it.

## Clarifications

### Session 2026-12-14

- Q: "Right-click makes the context a dropdown, not inserted as now": which menu? → A: a session row's menu in the sessions sidebar. It opened as a block under the row and pushed the rows below it down; it floats at the pointer instead.
- Q: How wide is the chat? → A: the transcript and the composer go up to 960 px (was 760).
- Q: What does "-" become in the composer? → A: "- " at the start of a line becomes a "•" bullet; "1. " starts a numbered list; a line break continues either; Tab moves an item in.
- Q: Where do running sub-agents show? → A: in the composer's control row, between the commands button and the agent, as in Claude Code for VS Code; it opens a popover with each sub-agent's details.
- Q: The macOS app menu name? → A: it comes from the app bundle; left for the release build.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Keys and tabs behave as in an editor (Priority: P1)

- **Given** a terminal tab with focus, **When** the user presses Tab or ⇧Tab, **Then** the shell gets the key (completion) and the focus stays in the terminal.
- **Given** three open files, **When** the user presses ⌘W three times, **Then** each press closes the tab in front; the tab beside a closed one comes to the front when the one shown before it is gone.
- **Given** a file with the caret in it, **When** the user presses ⌘⇧F, **Then** the Search tab opens (the right sidebar shows if it was hidden) with the caret in its field. ⌘F still finds in the file, with replace; ⌘⌥F opens replace in the file.
- **Given** a file, diff or merge tab, **When** the user middle-clicks it, **Then** it closes (asking first about unsaved changes as Close does).
- **Given** Settings is closed, **When** the user opens it, **Then** it shows General. While the tab stays open it keeps its page.

### User Story 2 - Folders and the Explorer (Priority: P2)

- **Given** Add Folder to Workspace, **When** the user picks several folders, **Then** each is added.
- The workspace folder rows in the Explorer no longer show the "LSP on/off" chip (the status bar is where it will be managed).
- The Explorer has a right-click menu on files, folders, workspace folders and the empty space below the tree, as VS Code's, and its "…" header button is gone (its items moved to that menu).

### User Story 3 - The chat (Priority: P1)

- **Given** a session row, **When** the user right-clicks it, **Then** its menu floats at the pointer over the list; the rows under it do not move; a click outside closes it.
- The transcript has a scrollbar that can be dragged.
- The transcript and composer column is at most 960 px wide by default; the width is a setting since `016`.
- **Given** a selection in a reply, **When** the user picks Quote (or Insert as quote / Insert from a side chat, or Ask in a Side Chat), **Then** the selection goes into that composer at the caret as a markdown block quote on lines of its own, followed by a blank line where the reply is typed; nothing is drawn above the composer. Several quotes and answers fit in one message.
- **Given** a running Claude Code sub-agent (its Agent or Task tool), **Then** the composer shows "1 agent" / "N agents" between the commands button and the agent; clicking it opens a popover with each running sub-agent's description, type, running time, prompt and its latest tool calls. When none runs, the control is not shown.

### User Story 4 - Lists in the composer (Priority: P2)

- **Given** an empty line, **When** the user types "- ", **Then** it becomes "• ".
- **Given** a line "• a" or "1. a", **When** the user presses ⇧⏎, **Then** the next line starts with "• " or "2. " at the same indent; on an empty item ⇧⏎ removes the marker and ends the list.
- **Given** a list item, **When** the user presses Tab, **Then** the item moves one level in (a numbered item starts over at 1).
- Bullets are sent to the agent as markdown "- ".

### User Story 5 - Font sizes (Priority: P2)

- Settings has `editor.font_size`, `terminal.font_size` and `chat.font_size` (defaults 13, 13 and 14), each applied at once; the composer stays one size above the chat text. Since `016` each follows the Appearance page until it is set, which gives the same defaults.

## Deviations from the design

- The chat column is 960 px by default, not the 760 `Main.dc.html` is drawn at. The design's README says 960 too since `8ae08a9`.
- Quotes no longer show as rows above the composer (`028`/`031` quote rows); they are text in the draft. Messages sent before keep showing their quotes.
- The Explorer header loses the "…" button.

## Requirements

- **FR-001** Core logic ships with tests: list editing and quote insertion in `coris_agent` (`lists.rs`, `compose::quote_insertion`), sub-agent fields from Claude Code's `_meta.claudeCode` (`toolName`, `parentToolUseId`) read in `acp.rs` only.
- **FR-002** Interactive changes have GPUI window tests.
- **FR-003** Saved sessions from before keep loading: the new `ToolCall` fields default when absent.
