# Feature Specification: Search results to the agent, and in a tab

**Feature Branch**: `feat/080-search-results-out` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Send search results to the agent, and Open in editor: make the parts of the Search view work that are still faded (Send to agent, Open in editor, Open New Search Editor)"

**Design reference**: `shoaldev/shoal-design` @ `46d598a`

**Screens**: `screens/SearchResults.dc.html` (this feature), `screens/Search.dc.html` (the summary line with "Open in editor" and "Send to agent", the title row)

**Depends on**: `010-search` and `055-find-in-folder` (the search and its list), `019-lsp` (the References tab, whose list has the same two links, "Send to agent" on a problem). `072-replace-in-files` adds to the search's list and `078-peek-call-hierarchy` to the References tab's; neither has to be built first.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

A search often ends in a task: "change these eleven places". Today the developer has to describe them to the agent again. `010` drew three parts for this and left them faded (its FR-013); this feature makes them work.

| Left out | Where it goes |
|---|---|
| Editing files through the results tab | Not planned; Enter opens the file, and `072` replaces |
| Saving a results tab as a file | Not planned; Copy All gives the text |
| Searching inside a session's worktree | A later spec; the Search view searches the workspace's folders (`010`) |
| Sending without the user pressing Send | Never (`027` FR-018) |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; each can still be changed before the plan.

- Q: Does "Send to agent" send? → A: No. It fills the message box, as it does in PROBLEMS and Tasks. The user adds what to do, and sees what leaves the machine.
- Q: Which session gets it? → A: The one in the Chat tab, or New session when there is none, as from PROBLEMS (`019` FR-029). A search spans folders, so the folder does not decide.
- Q: Are the files attached? → A: No. The places are plain text: file, line and the line's text. A mention for each would attach many files for a few lines, and the agent can open what it needs.
- Q: How much is sent? → A: What the list shows, at most 16 KB, the limit of Tasks (`033` FR-012). The text says how many are left out.
- Q: Can results be edited in the tab? → A: No. It is for reading and going through; two ways to replace would be one too many.

### Session 2026-12-25

- Q: With results of several folders, how are paths sent? → A: As the session's agent can open them: in its own folder without the folder's name, elsewhere in full. Confirmed by the user while planning.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send the results to the agent (Priority: P1)

The developer finds every use of an old function, presses "Send to agent", types "move these to the new one" and sends.

**Why this priority**: It turns a search into a task without typing the places again, which is what Coris is for.

**Independent Test**: With a session in the Chat tab and 11 results in 4 files, press "Send to agent": the message box holds the search, 4 files and 11 lines after what was already typed, the focus is in it, and nothing is sent.

**Acceptance Scenarios**:

1. **Given** results, **When** the user presses "Send to agent" in the summary line, **Then** the Chat tab shows, and the message box of its session gets, after any text already there: one line with the search and its counts, then each file with its lines, as "12: let order = refund(…)".
2. **Given** a search with options, a scope or include and exclude fields, **When** it is sent, **Then** the first line names those in use: "Results for "refund" (match case, in api, files *.rs): 11 in 4 files".
3. **Given** no session in the Chat tab, **When** the user presses it, **Then** New session opens with the text as its task.
4. **Given** more than 16 KB, **When** it is sent, **Then** the text stops at a whole line and ends with "… and 240 more in 31 files".
5. **Given** a session that works in its own worktree, **When** results are sent to it, **Then** the first line adds that they come from the folder's own files and its branch, since the lines may differ in the worktree.
6. **Given** references or callers in the References tab, **When** they are sent, **Then** the first line reads "References to refund" or "Callers of refund", and the rest is the same. Of a tree of calls only the first level goes: deeper ones do not call the function named.

---

### User Story 2 - Send only some of them (Priority: P1)

Of eleven places, two files matter. The developer sends just those.

**Why this priority**: A whole list is often too much; a shorter message gives a better answer.

**Independent Test**: Right-click a file with 6 matches and pick "Send to Agent": the message box holds that file and its 6 lines only.

**Acceptance Scenarios**:

1. **Given** a right click on a folder, file or match, **When** the menu opens, **Then** it has Open, "Send to Agent" and Copy, each for what is under that row (Open for a file or a match), and Dismiss once `072` is built.
2. **Given** a match, **When** it is sent, **Then** the message box gets a mention of the file and line followed by the line's text as a code span, so that nothing in it reads as the user's own words (FR-005).
3. **Given** matches dismissed from the list (`072`), **When** the list is sent, **Then** they are not in it.
4. **Given** two sends one after the other, **When** the second arrives, **Then** it is added after the first; nothing typed is lost.

---

### User Story 3 - Keep results in a tab (Priority: P2)

The developer works through forty places over an afternoon, and searches for other things meanwhile.

**Why this priority**: The Search view holds one list; the next search replaces it. Useful, but the list alone already covers short work.

**Independent Test**: Open results in a tab, run another search in the view: the tab still shows the first; Enter on a line opens the file there.

**Acceptance Scenarios**:

1. **Given** results, **When** the user presses "Open in editor", **Then** a tab named "Search: refund" opens with the search, its options and fields at the top, the counts, and each file with its lines, their numbers and the matches marked. The view keeps its own list.
2. **Given** the tab, **When** the user presses Enter or double-clicks on a line, **Then** the file opens at that match, and Go Back returns to the tab.
3. **Given** the tab, **When** the user turns on Context Lines, **Then** each match shows the 2 lines before and after it, joined where they meet.
4. **Given** the tab, **When** the user changes the search at its top, or presses Refresh, **Then** it searches again in that tab only.
5. **Given** the button "Open New Search Editor" in the view's title row, **When** pressed, **Then** the same tab opens empty with the focus in its search field, filled from the editor as Find in Files fills it (`055` US3).
6. **Given** the tab, **When** the user presses "Send to agent" or Copy All in it, **Then** it does so for the tab's results, without the context lines.
7. **Given** a tab whose files changed after the search, **When** the user goes to a line, **Then** the nearest place is shown, as from the view's list; the tab keeps its text until Refresh.

### Edge Cases

- **The search still runs**: "Send to agent" and "Open in editor" are disabled until it ends or is stopped.
- **No results, or a wrong expression**: the summary line has neither link, as today.
- **The list stopped at 10,000 matches** (`010` FR-006): the first line says "the first 10,000".
- **A very long line**: sent and shown cut as in the list, with "…".
- **Files of several folders**: a file of the folder the session works in is sent with its path in that folder, which its agent can open; any other with its full path. In the tab and in Copy, each path starts with its folder's name.
- **A result inside a file that holds secrets**: shown in the message box before it goes, like anything the user pastes. Ignored files are in the list only when the user turned "Use ignore files in search" off.
- **A running turn**: the text waits in the message box; sending it follows the queue of `028`.
- **Restart**: results tabs are not opened again; the files may have changed.

## Requirements *(mandatory)*

### Functional Requirements

**To the agent**

- **FR-001**: "Send to agent" MUST put the results in the message box as in User Story 1, after any text already there, with the focus in it, and MUST NOT send.
- **FR-002**: The text MUST hold only what the list shows: the search, its counts, paths, line numbers and lines. No file MUST be attached by sending a list, a folder or a file; a single match MUST be a mention, as in User Story 2.
- **FR-003**: The text MUST be at most 16 KB, cut at a whole line, and MUST say how many matches and files are left out.
- **FR-004**: The order MUST be that of the list, whether it shows as a tree or a list and whichever rows are folded.
- **FR-005**: Lines of files MUST be marked as quoted text, so that nothing in them reads as the user's own words or becomes a mention or a command of the message box.

**The tab**

- **FR-006**: "Open in editor" and "Open New Search Editor" MUST open results tabs as in User Story 3, more than one if the user wants, each with its own search.
- **FR-007**: The tab MUST be read only, and offer Find, Copy, Copy All, Context Lines, Refresh and "Send to agent", all by keyboard too.
- **FR-008**: Searching in a tab MUST follow `010` FR-004 to FR-006 and `055`: the same options, skipped files and limits, off the interface thread, cancelled when the tab closes.
- **FR-009**: A tab with 10,000 matches MUST scroll without stutter.

**Rows**

- **FR-010**: The menu of a row MUST offer Open, "Send to Agent" and Copy, for that row and what is under it, by pointer and by keyboard.

**Design of the change**

- **FR-011**: Building the text from results, with its limit, and the context lines MUST live in `coris_project` and be tested without a window (constitution I, II).
- **FR-012**: Results MUST NOT be logged or sent anywhere else (constitution IV).
- **FR-013**: Window tests MUST cover sending a list, a file and a match, with and without a session, the limit, a tab kept through another search, going to a line and Refresh.
- **FR-014**: The same change MUST update `010` (FR-013 and its deviations), `055`, `072` (Left out) and `docs/ARCHITECTURE.md` where it describes the search.

### Commands

| Command | Key | Where |
|---|---|---|
| Open New Search Editor | none | Palette, the Search view's title row |
| Open Search Results in Editor | none | Palette, the summary line |
| Send Search Results to Agent | none | Palette, the summary line |

Keys can be set in Settings › Keymap (`017`).

### Key Entities

- **Result list**: the search with its options, scope and fields, or the symbol asked about; its files with their matches; and whether it was cut.
- **Results tab**: a result list of its own, whether context lines show, and where the user is in it.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Scope in the results tab | Named in the counts ("in api") | The same; it is `./api` in the tab's "files to include" and can be changed there | `055` replaced the scope by that field |
| Code in the results tab | Syntax colours | Plain text with the matches marked | Colours need each whole file parsed; for single lines they are wrong inside strings and comments |
| Toggles for open editors and ignore files in the tab | Not drawn | Taken over from the Search view and named in the counts | As drawn |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: From a list of results to a message ready to send takes one click and the user's own words.
- **SC-003**: For a fixed set of searches, every line in the message is a line of the list, and the lines sent plus those reported left out equal the list's count.
- **SC-004**: In 100% of test runs, none of these actions sends a message or attaches a file the user did not pick.
- **SC-005**: A tab with 10,000 matches opens within 1 second in a release build.

## Assumptions

- The agent has its own tools to open the files named; the lines are there so that it knows which places are meant.
- User Stories 1 and 2 ship together; 3 can follow.
