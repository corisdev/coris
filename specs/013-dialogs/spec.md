# Feature Specification: Alert dialogs, toast and banner

**Feature Branch**: `feat/013-dialogs`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The one alert dialog frame of the design in five levels (info, confirm, warning, destructive, error), its variants (typed confirmation, error with details, unsaved changes with three choices, agent permission from another session), the toast and the banner that replace a dialog when no decision is needed, and the rules for wording, default button and focus. Depends on `003-main-shell`. Used by `004-git-panel` (discard, git errors), `005-git-graph` (switch while an agent works), `007-settings` and `012-main-window-controls` (language server warning, permission from another session), and since then by `018-editor` (unsaved changes), `027-agent-sessions` (permission from another session), `028-chat-details`, `031-agent-drafts`, `032-merge-editor`, `033-tasks`, `036-multi-window` (Quit) and `045-auto-update` (window banner).

**Design reference**: `corisdev/coris-design` @ `adafc19`

**Screens**: `screens/Dialogs.dc.html` (the frame, levels, variants, the look of one toast and one banner, the rules), `screens/Notifications.dc.html` (where toasts and banners go, timing and limits)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-17

- Q: How long does a toast stay, and where do toasts and banners appear? → A: As `Notifications.dc.html` (added to the design one day after this spec was written) says. Toasts: bottom right, 16 from the edge, 340 wide, 12 above the right sidebar's icon bar, or above the status bar when the sidebar is closed; newest at the bottom, at most 3, older ones collapsed into "+N more"; gone after 5 s, paused while hovered; errors stay until dismissed. Banners: a window banner under the title bar, a region banner under the tab bar of the column it concerns, a panel banner as the first item of its panel.
- Q: Where is "Don't ask again" remembered, and where is the question turned back on? → A: In a setting of the user layer, one per situation, owned by the spec that opens the dialog, and each such setting has a row in Settings that turns the question back on. This is what `036-multi-window` FR-007a built for Quit (`startup.confirm_quit`, Settings › General › Confirm before quitting). A workspace or folder layer can never turn a question off (constitution III).
- Q: The agent permission dialog opens by itself, and "Allow once" is its default. What if the user is typing and presses Enter as it appears? → A: The dialog ignores Enter for its first 500 ms, so a key meant for another field approves nothing (constitution III). Clicks and Escape work at once. A deviation from the design, which has no such delay.
- Q: What happens when a second dialog is requested while one is open? → A: One dialog at a time. The user cannot ask for a second one because the open one is modal. A request that arrives by itself (a permission from another session) waits: its session keeps its card and its "needs you" mark, and its dialog opens when the open one closes, oldest first, if the request is still pending and its session is still not on screen. This extends what `027-agent-sessions` built (no dialog while one is open).

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 4. The dialog frame, its levels and variants, the toast and the banner as reusable pieces of `coris_ui`, shown with the placeholder titles, texts and command lines of `crates/coris_ui/src/sample.rs`. Pressing a button closes the dialog and reports the choice to whoever opened it; nothing else happens.
- **Part B, real data**: User Story 5. This feature has no core crate of its own: each situation that opens a dialog belongs to the spec that owns it, and runs when that spec's core crate exists. Discard and git errors: `004-git-panel`, `coris_git` (M4 in `docs/ARCHITECTURE.md`). Switching a branch an agent works on: `005-git-graph`, `coris_git` (M5) and `coris_agent` (M6). Language server warning: `007-settings` and `012-main-window-controls`, `coris_lsp` (M2) and `coris_settings` (M1). Permission from another session and the agent update notice: `012-main-window-controls`, `coris_agent` (M6). Deleting a worktree and its branch: `coris_agent` worktrees (M6). Unsaved changes: the editor (M2). The merge banner: `coris_git` (M4).

## State of the code (2026-12-17)

Other specs landed first and built the pieces they needed, following this spec's ids and sizes. The plan starts from them and does not build them again.

- **Built** in `crates/coris_ui/src/dialog.rs`: the frame with the info, warning, destructive and error levels; the destructive dialog (`004`); the error dialog with collapsible details and Copy (`004`); unsaved changes with three choices (`018`); permission from another session (`027`); Quit with "Don't ask again" (`036`); several form dialogs on the same frame (Add Tag, Rename Branch, Merge, Reset, remotes), which stay with their own specs.
- **Built** in `crates/coris_ui/src/banner.rs`: the window banner in its warning (`001`) and info (`045`) tones.
- **Built by this spec** (Part A): the confirm level and "Don't ask again" as a piece of the frame; the typed confirmation; the focus ring on the default button, focus kept inside and returned on close; one icon shape per level; the 500 ms Enter guard and the queue of the permission dialog; the toast (`crates/coris_ui/src/toast.rs`), which replaced every message that used the component library's notification; the three banner places.
- **Part B, live today**: the destructive dialogs of `004`, `005`, `025` and `027` (discard, delete branch, reset, remove worktree); the error dialog with git's output (`004`: reset, clone); unsaved changes (`018`); permission from another session (`027`); Quit and Close window (`036`); the trust warnings (`004`, `033`); the window banners (`001`, `045`); failure and notice toasts in every panel.
- **Part B, waiting for its owner**: a caller of the typed confirmation (deleting a worktree with unmerged commits, a force push); a toast with Undo or with a session's event (`Toast::done`, `Toast::event`); a region banner and a panel banner (worktree removed outside, merge in progress); the agent update notice (info level with "Later"); switching a branch an agent works on (confirm level); the language server warning. Each piece is built and tested here; only the tests and the `shot` modes use it until its owner does.
- **Seen, not changed**: the "ACP log" of `027` opens in the error dialog though nothing failed; it belongs to `027`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One dialog frame in five levels (Priority: P1)

A developer meets the same dialog shape wherever Coris needs a decision, and can tell from its icon and wording how much is at stake.

**Why this priority**: Every other story and several other specs use this frame.

**Independent Test**: With the sample data, open each level; size, colors, icon and buttons match `Dialogs.dc.html`.

**Acceptance Scenarios**:

1. **Given** any dialog, **When** it opens, **Then** it is centered over the window on an overlay of black at 50%, 440 wide, on `panel` with a `border-strong` outline and a radius of 12.
2. **Given** the dialog body, **When** it renders, **Then** it has a padding of 18 (16 at the bottom), a round icon of 32 on the left with a gap of 14, a title at 15, weight 600, `foreground-bright`, and the text at 13 with a line height of 1.55; file names, branches and commands in the text use the code font in `foreground-bright`.
3. **Given** the dialog footer, **When** it renders, **Then** it is separated by a `border` line, has a padding of 14 by 18 and buttons 28 high, 10 apart, aligned right; buttons are `elevated` with a `border-strong` outline and `foreground-bright` text at 12, weight 500.
4. **Given** the info level, **When** it renders, **Then** the icon is `primary` on a `primary` tint, and there is one primary action (`primary` fill, `panel` text) besides a neutral one ("Later", "Restart 2 sessions" in the design).
5. **Given** the confirm level, **When** it renders, **Then** the icon is as in info, the primary action has the `primary` fill and the default focus, and a "Don't ask again" check box (14 square, radius 3, `subtle` outline on `sunken`, label in `muted` at 12) may sit on the left of the footer.
6. **Given** the warning level, **When** it renders, **Then** the icon is `warning` on a `warning` tint, Cancel is the default, the accepting button is neutral (no fill), and a check box may sit on the left of the footer (checked: `primary` fill).
7. **Given** the destructive level, **When** it renders, **Then** the icon is `danger` on `removed-background`, Cancel is the default, the destructive button has the `danger` fill with `panel` text and names what is lost ("Discard 3 files"), and there is no "Don't ask again".
8. **Given** the error level, **When** it renders, **Then** the icon is `danger` on `removed-background`, the title says what failed and the text what to do next, and the footer has Close and, when there is one, the next step as the default primary action ("Pull and retry").
9. **Given** the icons, **When** a level renders, **Then** each level has its own icon shape, so color is never the only signal.

---

### User Story 2 - Keyboard and focus (Priority: P1)

The developer answers a dialog without the mouse and never loses their place.

**Why this priority**: The rules of the design apply to every dialog; without them a destructive dialog could be confirmed by accident.

**Independent Test**: In a window test, open each level, press Enter and Escape, and Tab through the buttons; focus returns to the element that had it.

**Acceptance Scenarios**:

1. **Given** an open dialog, **When** it renders, **Then** the default button has a 2 px `primary` focus ring 2 px away from it.
2. **Given** an open dialog, **When** the user presses Enter, **Then** the default button runs; **When** the user presses Escape, **Then** the dialog cancels (for the error level, Escape closes).
3. **Given** a destructive or warning dialog, **When** it opens, **Then** Cancel is the default, so Enter cancels.
4. **Given** an open dialog, **When** the user presses Tab or Shift Tab, **Then** focus moves only between the dialog's own controls.
5. **Given** a dialog that closes, **When** it is gone, **Then** focus returns to where it was when the dialog opened.
6. **Given** any dialog, **When** its buttons render, **Then** each is a verb naming the result ("Discard 3 files", "Pause and switch", "Turn on"), never "Yes" or "OK" for a choice.

---

### User Story 3 - Variants for special cases (Priority: P2)

The developer gets extra protection when much is lost, sees raw output when something fails, and can answer an agent in another session without leaving the current one.

**Why this priority**: Each variant serves one situation owned by another spec; the frame works without them.

**Independent Test**: With the sample data, open each variant and use its extra control.

**Acceptance Scenarios**:

1. **Given** the typed confirmation variant, **When** it renders, **Then** below the text (12 apart) "Type the branch name to confirm" in `muted` at 12 sits above a 30-high field in the code font on `sunken` with a `border-strong` outline and a radius of 6, and the destructive button is disabled (at 45% opacity) until the field matches the name exactly.
2. **Given** the error variant with details, **When** it renders, **Then** below the text a block on `sunken` with a `border` outline and a radius of 6 has a 28-high header ("▾ Details" in `muted`, "Copy" in `primary` on the right) and the raw output in the code font, kept as written; the dialog is 520 wide while the details are open.
3. **Given** the details block, **When** the user presses its header, **Then** it collapses or expands, and the dialog width follows (440 or 520); **When** the user presses Copy, **Then** the raw output goes to the clipboard.
4. **Given** the unsaved changes variant, **When** it renders, **Then** the warning icon heads "Save changes to <file>?", "Don't save" sits alone on the left of the footer, and Cancel and Save (the default, `primary` fill) sit on the right.
5. **Given** the agent permission variant, **When** it renders, **Then** the outline is `approval-border`, the icon is `agent` on `approval-background`, the title reads "<agent> wants to run a command", the text names the session and its folder (code font) and says "The session is waiting for your answer.", the command sits in a block in the code font on `sunken` with a `border` outline, and the footer has "Open session" in `primary` at 12 on the left, Deny, and "Allow once" with the `agent` fill and the default focus ring.
6. **Given** the agent permission variant, **When** the user presses Open session, **Then** the dialog closes and the asking session comes on screen with its permission card (`012-main-window-controls`); Deny and Allow once decide the request as the card's buttons do.
7. **Given** the agent permission variant, **When** the user presses Enter within 500 ms of its opening, **Then** nothing happens and the dialog stays; after that Enter runs "Allow once". A click on any button and Escape work from the start.

---

### User Story 4 - Toast and banner instead of a dialog (Priority: P2)

The developer is not interrupted for things that can be undone or that only need to be known.

**Why this priority**: The design's rule "If it can be undone, don't ask" depends on the toast; but every dialog works without it.

**Independent Test**: With the sample data, show the three toasts and the three banners of `Notifications.dc.html`; a toast leaves by itself after 5 s, an error toast stays, a banner stays until its state ends.

**Acceptance Scenarios**:

1. **Given** an action that is done and can be undone, **When** it completes, **Then** a toast 40 high, on `elevated` with a `border-strong` outline and a radius of 8, shows a `success` check, the result in `foreground-bright` ("Discarded 1 file") and "Undo" in `primary`, weight 500, on the right.
2. **Given** a toast, **When** the user presses Undo, **Then** the action is reversed and the toast closes; **When** nobody touches it, **Then** it disappears by itself after 5 s; the time does not run while the pointer is over it.
3. **Given** toasts, **When** they show, **Then** they stack bottom right, 16 from the window's edge, 340 wide, 8 apart, newest at the bottom, 12 above the icon bar of the right sidebar, or above the status bar when the sidebar is closed; each has a minimum height of 40, a padding of 8 by 12, a 16 icon, and may carry a second line in `muted` at 12; text that does not fit is cut with "…".
4. **Given** more than 3 toasts, **When** a fourth arrives, **Then** the 3 newest show and the older ones collapse into one "+N more" line above them; a collapsed toast shows when a place frees, and its 5 s start then.
5. **Given** something failed and no decision is needed, **When** the toast shows, **Then** it has a `danger` icon (a circle with a cross), what failed ("Push failed") and where ("agent/refund · remote rejected"), "Details" in `primary` and a × to dismiss, and it stays until dismissed; Details opens the error dialog with the output.
6. **Given** an event elsewhere (a session finished), **When** the toast shows, **Then** it has the event's icon, two lines and one action in `primary` ("Open") that goes there and closes the toast.
7. **Given** a state that lasts, **When** it begins, **Then** a banner 34 high on a `warning` tint shows a `warning` icon, the state in `foreground-bright` ("Merge in progress · 1 conflict") and an action in `primary` ("Resolve"), and stays until the state ends.
8. **Given** a banner, **When** it is placed, **Then** it is one of three kinds: a window banner under the title bar, full width, pushing the content down, for the whole app, at most one; a region banner under the tab bar of the column it concerns, for the session or file on screen, gone with its tab, at most one per region; a panel banner as the first item of its panel, inset 8 with a radius of 6, for a state of that panel (merge, rebase, detached HEAD), with no dismiss button.

---

### User Story 5 - The situations that open each level (Priority: P3)

Part B. Each dialog appears for the real event that needs it, with the real names and counts.

**Why this priority**: Depends on the core crates of other specs; the frame is useful before.

**Independent Test**: For each owning spec once it is built, trigger its situation and check the dialog level, wording and default button against this spec.

**Acceptance Scenarios**:

1. **Given** a decision another spec needs, **When** it arises, **Then** the dialog of the level that spec names opens, with the real file names, branches, sessions, folders and counts in place of the sample text.
2. **Given** a confirm dialog with "Don't ask again" checked, **When** the user confirms, **Then** the same dialog is not shown again for that situation and the confirmed choice is applied. The answer is kept in a setting of the user layer that belongs to the situation's own spec, and a row in Settings turns the question back on; Cancel with the box checked saves nothing.
3. **Given** a permission request from a session that is not on screen, **When** it arrives, **Then** the agent permission variant opens; for the session on screen, the card in its chat is enough and no dialog opens.
4. **Given** an error with output, **When** the error dialog opens, **Then** Details holds the output exactly as received.

### Edge Cases

- A second dialog is requested while one is open (for example two permission requests from two sessions): only one dialog shows. The later request waits in its session, which keeps its card and its mark, and its dialog opens after the first closes, oldest first. A request that was answered in its card, cancelled by its agent, or whose session came on screen while waiting opens no dialog.
- A dialog is open and a toast arrives: the toast shows over the overlay and can be read, but its buttons are reached only after the dialog closes; its 5 s start when the dialog closes.
- The same toast is asked for twice in a row (the same failure repeated): one toast shows, and its time starts again.
- A workspace or folder setting tries to turn a question off: it is ignored; only the user layer can.
- A very long title, file list or command: the text wraps inside the 440 (or 520) width; the code block keeps one line per output line and can scroll.
- The typed confirmation field matches except for case or spaces: the button stays disabled; only an exact match enables it.
- The window is narrower than the dialog plus margins: the dialog keeps its width as long as the window's minimum size (1180) allows, which it always does.
- A dialog opens while a text field has focus: Enter answers the dialog, not the field, because focus is inside the dialog. The agent permission variant, which opens by itself, ignores Enter for its first 500 ms.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: `coris_ui` MUST offer one dialog frame with the five levels and four variants of `Dialogs.dc.html`; other specs MUST use it instead of their own.
- **FR-002**: The frame MUST be modal: an overlay of black at 50% blocks the rest of the window while it is open.
- **FR-003**: Enter MUST run the default button and Escape MUST cancel; the default MUST be Cancel for the warning and destructive levels.
- **FR-004**: Focus MUST stay inside the dialog while it is open and return to its previous place when it closes.
- **FR-005**: Each level MUST have its own icon and wording, not only its own color.
- **FR-006**: The destructive level MUST NOT offer "Don't ask again"; the typed confirmation's button MUST stay disabled until the typed text matches exactly.
- **FR-007**: The error details MUST be collapsible, copyable, shown in the code font without reflow, and widen the dialog to 520 while open.
- **FR-008**: A toast MUST disappear by itself after 5 s, with the time stopped while the pointer is over it, except an error toast, which MUST stay until dismissed. A toast MAY carry one action (Undo, Open, Details). A banner MUST stay until its state ends.
- **FR-008a**: Toasts MUST be placed and limited as `Notifications.dc.html` says: bottom right, 340 wide, above the right sidebar's icon bar or the status bar, newest at the bottom, at most 3 shown with the rest as "+N more".
- **FR-008b**: Banners MUST be offered in the three places of `Notifications.dc.html` (window, region, panel), at most one per place; the window banner that exists is kept.
- **FR-008c**: Only one dialog MUST show at a time; a request that arrives while one is open MUST wait and open afterwards, oldest first, only if it still needs an answer.
- **FR-008d**: Every message that today uses the component library's notification MUST use the toast of this spec, so there is one look for all of them.
- **FR-009**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`. The design's `primary` and `warning` icon tints and the banner's outline have no token in `theme.rs` yet; this feature adds them there, as the existing tint tokens are.

**Part B, real data** (each situation depends on the crate and milestone of the spec that owns it; see Two parts)

- **FR-010**: Each owning spec MUST open the level it names; a dialog MUST NOT be used where the action can be undone, which gets a toast with Undo instead.
- **FR-011**: The agent permission variant MUST appear only when the asking session is not on screen, and its decision MUST go back to that session only (constitution III).
- **FR-010a**: "Don't ask again" MUST be saved only when the user confirms, only in the user layer, in a setting the owning spec names, and that setting MUST be shown in Settings. The destructive level, and any question asked because work is running, MUST NOT offer it.
- **FR-011a**: The agent permission variant MUST ignore Enter for the first 500 ms after it opens, so that a key typed for something else never approves a request (constitution III).
- **FR-012**: Error details MUST show the output as received, and MUST NOT contain credentials that Coris added (constitution IV); Coris adds none.

### Key Entities

- **Dialog**: level, icon, title, text, optional extra (check box, typed field, details, command block), buttons, default button.
- **Dialog result**: the button chosen, plus the check box state or typed text.
- **Toast**: kind (done, event, error), text, optional second line, optional action; an error also has a dismiss button.
- **Banner**: place (window, region, panel), tone, lasting state text, one action, the condition that ends it.
- **Waiting request**: a dialog asked for while another was open, with the check that it is still needed.

## Out of scope

Deciding which situations open a dialog (each owning spec does); the content of the Brand screen; notifications outside the window (`014-settings-general`); any other dialog shape, such as a form dialog with fields (New session is its own screen, `006-new-session`).

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Agent permission dialog | Enter runs "Allow once" as soon as the dialog shows | Enter is ignored for the first 500 ms | The dialog opens by itself; an Enter meant for the composer must not approve a command (constitution III) |
| Destructive icon | A triangle, as the warning level | An octagon with "!" | FR-002: color is never the only signal, so each level has its own shape |
| Warning sample | "Turn on language servers for infra?" with a "Trust this folder" box | The `shot` mode shows "Trust infra and run git?" | The language server warning belongs to `007`/`012`; the trust warning is the one that exists |
| Region and panel banners | Shown in the session column and the Source Control panel | Built and tested as places of `banner.rs`; no slot in the shell | No state supplies one yet; the owning spec places it where its state lives (constitution VI) |
| Sample content | In `sample.rs` | In the `shot` modes of `visual.rs` | It has one use, the screenshots; `sample.rs` is the shell's placeholder data |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 every level is 440 wide (520 with details open), with a radius of 12, a 32 icon and 28-high buttons, matching `Dialogs.dc.html` within 1 px.
- **SC-003**: Window tests show, for each level, that Enter runs the default, Escape cancels, Tab stays inside, and focus returns after closing.
- **SC-004**: A window test shows the typed confirmation's button enabled only when the text matches exactly.
- **SC-006**: Window tests show a toast gone after 5 s and still there while hovered, an error toast that stays until dismissed, and a fourth toast collapsing the oldest into "+1 more".
- **SC-007**: A window test shows two permission requests from two sessions that are not on screen opening two dialogs one after the other, never two at once, and no second dialog when the second request was answered meanwhile.
- **SC-007a**: A window test shows Enter doing nothing in the first 500 ms of the agent permission dialog and allowing once after it.
- **SC-008**: At 1440×900 the toast stack and the three banners match `Notifications.dc.html` within 1 px.
- **SC-009**: No message in the app uses a look other than the dialog, toast and banner of this spec.
- **SC-005** (Part B): For every dialog an owning spec opens, the level, default button and wording follow this spec.

## Assumptions

- "Claude Code was updated", "Add refund endpoint", the file names, branches, commands and git output in the design are sample data; only the shapes, levels and rules are requirements.
- The design's notes under each dialog ("Something happened; nothing is at risk", "Work is lost…") define when each level is used, and are followed by the specs that open them.
- `gpui-component`'s dialog carries this frame, as `004-git-panel` built it.
- The check box of the warning level ("Trust this folder" in the design) is a choice of that dialog, not "Don't ask again"; it is stored where its own spec says (trusted folders: the state database, constitution III).
- The design does not say what pressing "+N more" does; it is a count only, and the older toasts show in turn.
- Which actions get Undo is decided by the spec that owns the action; this spec only provides the toast that offers it.
- The form dialogs that reuse the frame (Add Tag, Rename Branch, Merge, Reset, remotes) belong to their own specs and are not changed here.
