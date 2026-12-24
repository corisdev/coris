# Feature Specification: Workbench feedback (Git Graph branches, commit message, diff tabs, chat, editor)

**Feature Branch**: `feat/057-workbench-feedback` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-21

**Status**: Implemented

**Input**: User feedback: the Git Graph shows several chosen branches; the commit message the agent drafts keeps its line breaks; a diff tab has the tab menu; a sub-agent folds; a pasted image shows in the composer; inline code and selected text are easy to see in the chat, and the selection menu is one row above the selected line; the editor copies a file's remote URL with its lines; the inline blame card shows only when the pointer rests on the blame text.

**Design reference**: `shoaldev/shoal-design` @ `7c0beff`. The Deviations section lists the changes.

## Clarifications

### Session 2026-12-21

- Q: Which commit does Copy Remote URL + Line link? → A: HEAD's, so the link keeps pointing at the lines copied (a permalink, as VS Code's "Copy GitHub Permalink"). The remote is the one the current branch tracks, else `origin`, else the first.
- Q: Which bugs only need the code to follow an existing spec? → A: the sub-agent that does not fold (`049` US1), the image not drawn in the composer (`028` US4.4, US4.6, whose "chips only" deviation is dropped), the blame card on click (`018` US8.3, made precise).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Git (Priority: P1)

- The Git Graph's Branches list ticks branches: each tick or untick redraws the graph from the ticked branches and keeps the list open; the chip names them; "Show All", or unticking the last one, draws every branch (the design's "Tick the branches to draw" hint, `024`).
- The commit message field takes several lines: it is 28 high at one line and grows to 8; Enter breaks the line and Ctrl+Enter commits. The message the agent drafts keeps its subject, blank line and body.
- A right-click on a diff tab opens the file tab's menu (`018` US7): the close items act on the group's file and diff tabs, Copy Path, Copy Relative Path and Reveal in Explorer use the diffed file (hidden for a group of changes), Split and Move work; there is no Pin.

### User Story 2 - Agent chat (Priority: P1)

- A sub-agent's block folds when its call ends, whether or not the agent reported the child idle; a block the user folded or opened goes back to the default when it starts or ends (`049` US1).
- A pasted or dropped image shows as a 64 × 48 thumbnail in the composer, the new session draft and the sent message (`028` US4).
- Inline code reads in `SUCCESS` on `SELECTED`; selected text is `PRIMARY` at 30 %, visible on the background and on a message's bubble.
- Selecting text, or right-clicking it, opens a one-row toolbar (Ask in a Side Chat, Quote or Insert as quote, Copy) whose bottom sits 4 px above the selection's first line, at its left end.

### User Story 3 - Editor (Priority: P1)

- "Copy Remote URL + Line", in a file tab's menu and the editor's context menu (whose items `084` decides), copies the file's page on its remote at HEAD with the selected lines (or the cursor's line): GitHub `blob/<sha>/<path>#L3-L7`, GitLab `-/blob/…#L3-7`, Bitbucket `src/…#lines-3:7`, Gitea and Codeberg `src/commit/…#L3-L7`. A toast says it was copied, or why not (no repository, no remote, no commit, a remote that is not a web address).
- The inline blame card opens only when the pointer rests (300 ms) on the blame text itself, after it was off that text since the last click and since the caret came to the line; the rest of the line and the space past the text open nothing (`018` US8.3).

## Deviations from the design

- The chat's selection menu is one row above the selection (design `ChatDetails` card 2: a vertical menu under it); recorded in `028`.
- Inline code colors (design: mono only, no fill); recorded in `050`.

## Requirements

- **FR-001** Git Graph branch ticks (US1). Window test: two ticked branches draw both histories, the list stays open, unticking both draws every branch.
- **FR-002** Multi-line commit field (US1). Window test: a filled message keeps its lines; the field is 28 high at one line.
- **FR-003** Diff tab menu (US1). Window test: Copy Relative Path, Close Others and Close on a diff tab.
- **FR-004** Sub-agent folding (US2). Unit test: a finished call ends a child reported running. Window test: blocks fold when their calls end and the chevron opens them.
- **FR-005** Inline code and selection colors (US2).
- **FR-006** Selection toolbar (US2). Unit test of its position; the existing selection tests keep passing.
- **FR-007** Copy Remote URL + Line (US3). `coris_git` builds the URL from the remote, the commit, the path and the lines (unit tests per host, none for a local remote). Window test: the tab menu copies the cursor's line, then the selected lines.
- **FR-008** Inline blame hover (US3). Window tests: only the blame text opens the card, and not right after a click until the pointer has left it.
