# Feature Specification: Peek, callers, and asking the agent for a fix

**Feature Branch**: `feat/078-peek-call-hierarchy` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Peek Definition and References without leaving the diff under review; Call Hierarchy, to know what an agent's change affects; and 'ask the agent to fix' in the Quick Fix menu"

**Design reference**: `corisdev/coris-design` @ `0084a46`

**Screens**: `screens/CodeEdits.dc.html` (the Quick Fix menu), `screens/Search.dc.html` (the result list, reused for callers), `screens/MenuBar.dc.html` (Go menu). No screen shows the peek panel; to be requested in `../coris-design` before the plan.

**Depends on**: `019-lsp` (definitions, references, the Search tab list, places visited), `021-source-control-review` and `030-agent-review` (diffs). User Story 4 depends on `075-lsp-code-edits` (the Quick Fix menu).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Reviewing a change raises two questions: what is this, and who else uses it? Today both take the developer away from the diff. This feature answers them in place.

| Left out | Where it goes |
|---|---|
| Editing code inside the peek panel | Not planned; Enter opens the file |
| Peek at implementations and type definitions | A later spec, with going to them |
| Type hierarchy | A later spec |
| Drawing calls as a graph | Not planned |
| Fixes written by the agent without a message the user sends | Never (`027` FR-018) |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Do F12 and Shift F12 change? → A: No. Peek has its own keys; F12 still goes to the definition and Shift F12 still lists references in the Search tab.
- Q: Where are callers shown? → A: In the Search tab, as references are: a tree there stays while the user moves through code, and needs no new view.
- Q: In which diffs does peek work? → A: In those whose new side is the file as it is now. A server knows only current text, so older versions and the removed lines have none.
- Q: Does "Ask the agent to fix this" send? → A: No. It fills the message box, like "Send to agent" in PROBLEMS.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Peek at a definition (Priority: P1)

In the diff of an agent's change, the developer presses the Peek key on a function they do not know, reads it below the line, and presses Escape to go on.

**Why this priority**: It is the question asked most in a review, and leaving the diff loses the place.

**Independent Test**: In a diff, peek at a function of another file: its code shows under the line; Escape closes it, with the diff at the same scroll and the cursor where it was.

**Acceptance Scenarios**:

1. **Given** the cursor on a symbol in a file, **When** the user presses the Peek Definition key or picks it from the context menu, **Then** a panel opens below the line, pushing the lines under it down, with the definition's file, path and code, scrolled to the definition and highlighted.
2. **Given** a diff whose new side is the file as it is now, **When** the user does the same on that side, **Then** it works as in a file, in both the split and the inline form.
3. **Given** the panel, **When** the user presses Escape or its close button, **Then** it closes, and the focus, cursor and scroll are as before.
4. **Given** the panel, **When** the user presses Enter, double-clicks in its code or presses its title, **Then** the file opens there, and Go Back returns (`019` FR-013).
5. **Given** several definitions, **When** the panel opens, **Then** they are listed at its right; ↑ and ↓ show each.
6. **Given** a symbol in the panel's code, **When** the user peeks at it, **Then** the panel shows that one, and its Back button returns to the one before.
7. **Given** no definition, **When** the user presses the key, **Then** the short message of `019` US5 shows and no panel opens.

---

### User Story 2 - Peek at references (Priority: P2)

The developer sees where a changed function is used without leaving it.

**Why this priority**: The Search tab already lists references; this keeps the eyes on the code.

**Independent Test**: Peek at the references of a function used in 3 files: they are listed by file beside the code of the first; ↓ shows the next.

**Acceptance Scenarios**:

1. **Given** the cursor on a symbol, **When** the user presses the Peek References key, **Then** the same panel shows, with the uses grouped by file at its right, their number, and the code of the chosen one.
2. **Given** the panel, **When** the user presses "Open in Search", **Then** the list moves to the Search tab as Shift F12 shows it, and the panel closes.

---

### User Story 3 - See who calls it (Priority: P1)

The agent changed what a function returns. The developer lists its callers, and theirs, to see what that reaches.

**Why this priority**: References also list imports and mentions, and stop after one step; the effect of a change is followed through calls.

**Independent Test**: For a function called by two others, one of which is called by a third: Show Callers lists the two; opening the first shows the third; a click goes to the call.

**Acceptance Scenarios**:

1. **Given** the cursor on or in a function, **When** the user runs Show Call Hierarchy, **Then** the Search tab shows "Callers of <name>" with one row per caller: its name, file and line, and how many calls when more than one.
2. **Given** a caller, **When** the user opens its row, **Then** its own callers are asked for and shown under it, and so on.
3. **Given** the list, **When** the user presses the button in its title row, **Then** it turns to "Called by <name>", what the function calls, and back.
4. **Given** a row, **When** the user clicks it, **Then** the file opens at the call; F4 and Shift F4 go through the rows shown.
5. **Given** a caller already above itself in the tree, **When** it shows, **Then** it is marked "again" and does not open further.
6. **Given** callers in files with uncommitted changes, **When** they show, **Then** they carry the file's Git letter, so that callers the agent did not touch stand out.
7. **Given** a function without callers, **When** the list shows, **Then** it reads "No callers found in <folder>".

---

### User Story 4 - Ask the agent for a fix (Priority: P2)

The server offers no good fix. In the same menu the developer picks "Ask the agent to fix this".

**Why this priority**: The way exists in PROBLEMS; this puts it where the eyes are.

**Independent Test**: On an error with no server fix, press Ctrl .: the menu has the agent's entry; picking it fills the message box of the folder's session with the file, line and message, and sends nothing.

**Acceptance Scenarios**:

1. **Given** the cursor on a line with a problem, **When** the Quick Fix menu opens, **Then** its last group holds "Ask the agent to fix this", also when the server offers nothing.
2. **Given** that entry, **When** picked, **Then** it does what "Send to agent" does in PROBLEMS (`019` US3), for the problem at the cursor; with several on the line, for all of them.
3. **Given** a line without a problem, **When** the menu opens, **Then** the entry is not there.
4. **Given** a problem without a server fix, **When** the cursor rests on it, **Then** no light bulb shows; the key and the context menu still open the menu.

### Edge Cases

- **Peek near the bottom of the view**: the view scrolls so that the line and the whole panel are visible.
- **A small pane**: the panel takes at most half its height, and at least 6 lines; the list at its right goes below a width of 480.
- **The file changes while the panel is open**, by the user or an agent: the panel stays and shows the new text; if the line it hangs from is deleted, it closes.
- **A second peek in the same file**: replaces the first. Another tab keeps its own until it is closed.
- **A definition outside the workspace**: shown, marked "read only" (`019` FR-014). One in a refused file shows the refusal message in the panel.
- **A diff of a session's worktree**: works when a server runs for that worktree; else the commands are disabled with "Language servers are off for <folder>".
- **A server without call hierarchy**: Show Call Hierarchy is disabled with "<server> cannot list callers".
- **A slow or stopped server, an answer to old text**: the rules of `019` (FR-016) hold.
- **A method called through a trait or an interface**: the server decides which callers it knows; the list says nothing more than it answers.
- **A long list**: 1,000 callers per level are shown, then "and more".

## Requirements *(mandatory)*

### Functional Requirements

**Peek**

- **FR-001**: Peek Definition and Peek References MUST work as in User Stories 1 and 2, in files and in diffs whose new side is the file as it is now. In any other diff they MUST be disabled with the reason.
- **FR-002**: Opening and closing the panel MUST NOT change the text, the undo history, line numbers, the matching of lines in a split diff, or the places visited.
- **FR-003**: The panel's code MUST be read only, with the highlighting of the editor, and MUST show unsaved edits of an open file.
- **FR-004**: The panel MUST work by keyboard alone, take the focus when it opens, and be named to screen readers with the symbol, file and line.

**Call hierarchy**

- **FR-005**: Show Call Hierarchy MUST show callers and called functions in the Search tab as in User Story 3, in the rows of `010`. It MUST replace the list there as references do, and a new search MUST replace it.
- **FR-006**: Each level MUST be asked for only when its row is opened, and MUST be cancelled when the list is replaced.
- **FR-007**: The list MUST keep its results when files change, and MUST offer Refresh; a click on a row whose place has moved MUST go to the nearest line, as in `010`.

**The agent**

- **FR-008**: "Ask the agent to fix this" MUST only fill the message box, with what "Send to agent" of `019` FR-029 puts there, and MUST NOT send.

**Design of the change**

- **FR-009**: None of these commands MUST start a server or trust a folder (constitution III).
- **FR-010**: Finding what a diff's line is in the current file, and building the tree of calls, MUST live in core crates and be tested without a window; protocol types MUST NOT leave `coris_lsp` (constitution I, II, V).
- **FR-011**: Window tests MUST cover peek in a file and in both forms of a diff, closing it with the place kept, several definitions, peek inside the panel, callers over two levels, a function that calls itself, and the agent's entry.
- **FR-012**: The same change MUST update `019`, `035`, `075` (the menu and its "No quick fixes here" note) and `docs/ARCHITECTURE.md`.

### Shortcuts

| Command | Linux | macOS | Menu |
|---|---|---|---|
| Peek Definition | Alt F12 | ⌥ F12 | Go, after Go to Definition |
| Peek References | Shift Alt F12 | ⇧ ⌥ F12 | Go, after Go to References |
| Show Call Hierarchy | Shift Alt H | ⇧ ⌥ H | Go, after Peek References |

They act when a file or a diff has the focus, and are listed in Settings › Keymap (`017`).

### Key Entities

- **Peek**: the place it hangs from, the symbol, the places found, the one shown, and those shown before it.
- **Call**: a function, its file and place, and the places it calls from.
- **Call tree**: the function asked about, the direction, and the levels opened so far.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Peek panel | Not drawn | Below the line, `primary` line above and below | To be drawn before the plan |
| Callers | Not drawn | The result rows of `Search.dc.html` | As references are |
| Quick Fix menu's last group | "MORE ACTIONS" | A group "AGENT" after it | This entry leaves the server's own fixes together |
| Go menu | Without these three | Three more items | A command needs a place to be found |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: After a peek is opened and closed, scroll, cursor and selection are exactly as before, in files and in both forms of a diff, in tests.
- **SC-003**: The panel shows within 100 ms of the server's answer, for files up to 5 MiB.
- **SC-004**: In a test Rust folder, the callers listed for a fixed set of functions are all of their direct calls, and no imports or comments.
- **SC-005**: A reviewer reads a definition and is back in the diff in two key presses.

## Assumptions

- The diff views do not talk to a server today; giving their new side the file's place in the server is part of this feature.
- The editor component may not support a panel between lines; if so, the plan may use one that floats over the lines below, and FR-002 still holds.
- User Story 3 does not need 1 and 2, and can ship first.
