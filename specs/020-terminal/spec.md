# Feature Specification: Terminal

**Feature Branch**: `feat/020-terminal` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-12

**Status**: Implemented

**Input**: Milestone M3 of `docs/ARCHITECTURE.md`: the Terminal tab of the center column becomes a real terminal. One pseudo-terminal per terminal, several terminals, the shell starts in a workspace folder, resize, scrollback, copy and paste, theme colours, and agent CLIs (`claude`, `codex`) running inside it. Done when `claude` runs inside the app.

**Design reference**: `shoaldev/shoal-design` @ `fc62caf`

**Screens**: `screens/Main.dc.html` (center column, Terminal tab: the 30 high terminal bar with its chips and "+", the terminal body)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`003-main-shell` drew the Terminal tab with sample lines and two sample chips ("claude", "zsh"). This feature replaces the sample with running terminals.

- `coris_terminal`: starting a program in a pseudo-terminal, feeding it keys, reading its output, keeping the screen and scrollback, resizing, and noticing that it exited.
- `coris_settings`: the `[terminal]` settings (shell program and arguments).
- `coris_ui`: the terminal bar (one chip per terminal, "+"), the terminal body (text, colours, cursor, selection, scrolling), keyboard and mouse input, copy and paste.

Not part of this feature:

| Left out | Where it goes |
|---|---|
| A terminal bound to an agent session ("Same session as Chat, shown as the raw CLI"), starting a CLI session from the New session dialog | `006-new-session` Part B and M6 |
| A terminal in a split pane | `011-split-view` Part B; terminals side by side in the Terminal tab: `071-terminal-links-find-split` |
| Find in the terminal, links that open on click | `071-terminal-links-find-split` |
| Shell integration (command marks, cwd tracking) | Later |
| Terminal settings page (font, cursor style, scrollback size) | Later; the values are constants in this feature |

## Clarifications

### Session 2026-12-12

- Q: In a workspace with several folders, which folder does a new terminal start in? → A: The folder that holds the file of the active editor tab; with no file tab open, the workspace's first folder; with no folder, the home directory. No folder menu.
- Q: Does "+" start agent CLIs directly? → A: No. "+" opens a shell; the developer types `claude` or `codex`. Starting a CLI directly belongs to `006-new-session` Part B and M6.
- Q: Are terminals remembered across restarts? → A: No. A reopened workspace starts with no terminal.
- Q: Ask before closing a terminal, or quitting, while a program runs? → A: Yes, only when the foreground program is not the shell; quitting asks once for all such terminals.
- Q: Which shell runs when nothing is configured? → A: The user's own shell: if zsh (or bash, fish) is installed, the terminal uses it; `/bin/sh` is only the last resort. Order: `$SHELL`, the account's login shell, the first installed of zsh, bash, fish, then `/bin/sh`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A shell in the Terminal tab (Priority: P1)

The developer opens the Terminal tab and gets a working shell in the workspace folder. They run commands, see coloured output, and use full-screen programs.

**Why this priority**: Without this there is no terminal. Every other story builds on it.

**Independent Test**: Open a folder, select Terminal, run `pwd`, `ls --color`, `vim` and `htop` (or `top`), quit them, and type `exit`.

**Acceptance Scenarios**:

1. **Given** a workspace with no terminal yet, **When** the user selects the Terminal tab, **Then** one terminal starts running the user's shell in the folder that holds the file of the active editor tab (the workspace's first folder when no file tab is open) and its chip is shown active in the terminal bar.
2. **Given** a running terminal, **When** it renders, **Then** the body is on `background` in the code font at 13 with a line height of 21, padded 14 top and bottom and 18 left and right, as in `Main.dc.html`, and the text grid fills the body.
3. **Given** a running terminal with focus, **When** the user types, **Then** each key reaches the program, including Enter, Backspace, Tab, Esc, arrows, Home, End, Page Up, Page Down, function keys and Ctrl combinations (Ctrl C interrupts, Ctrl D ends input).
4. **Given** a program that writes colours, bold, italic, underline, 256 colours or 24-bit colours, **When** it renders, **Then** they show; the 16 base colours come from the One Dark Pro terminal palette and default text and background match the theme.
5. **Given** a full-screen program (vim, less, top), **When** it runs and exits, **Then** it uses the alternate screen and the shell's earlier output comes back as it was.
6. **Given** a terminal, **When** the center column changes size (window resize, the right sidebar shown or hidden), **Then** the grid changes to the new rows and columns, the program is told the new size, and full-screen programs redraw to fit.
7. **Given** text with wide characters (CJK, emoji) or combining marks (Vietnamese diacritics), **When** it renders, **Then** each takes the right number of cells and the cursor stays aligned.
8. **Given** an input method (Vietnamese Telex, Japanese), **When** the user composes text, **Then** the composition shows at the cursor and only the committed text is sent to the program.

---

### User Story 2 - `claude` runs inside the app (Priority: P1)

The developer types `claude` (or `codex`) in a terminal and uses the agent's own interface without leaving Coris.

**Why this priority**: This is the milestone's done condition: a working agent at the lowest cost, before ACP (M6).

**Independent Test**: In a folder with git, run `claude`, ask it to read a file, approve a tool call with the arrow keys and Enter, write a multi-line prompt, and quit it with Ctrl C twice.

**Acceptance Scenarios**:

1. **Given** the agent's CLI is installed and logged in, **When** the user runs it in a terminal, **Then** its interface renders as in a standalone terminal (boxes, colours, spinner, the input area) and responds to the keys it documents.
2. **Given** the CLI asks a question with a numbered list, **When** the user presses arrows, digits and Enter, **Then** the choice is made.
3. **Given** a multi-line paste, **When** the user pastes into the CLI, **Then** it arrives as one paste (bracketed paste), not as several submitted lines.
4. **Given** the CLI is running, **When** its label changes, **Then** the chip shows the name of the program in the foreground ("claude"), and returns to the shell's name ("zsh") when it exits.
5. **Given** the CLI is not installed, **When** the user runs it, **Then** the shell's own "command not found" shows; Coris adds nothing.
6. **Given** the terminal bar, **When** the user presses "+", **Then** it opens a shell, not an agent; starting an agent CLI directly is left to `006-new-session` Part B.

---

### User Story 3 - Several terminals (Priority: P1)

The developer keeps a shell and an agent CLI open side by side as chips and switches between them.

**Why this priority**: An agent usually runs in one terminal while the developer works in another; the design shows two chips.

**Independent Test**: Open three terminals with "+", run something long in the first, switch to the others, come back, and close one.

**Acceptance Scenarios**:

1. **Given** the terminal bar, **When** the user presses "+", **Then** a new shell starts in the same folder rule as User Story 1 and its chip is added at the end and becomes active.
2. **Given** several terminals, **When** the user clicks a chip, **Then** that terminal is shown; the others keep running and keep their output.
3. **Given** the active chip, **When** it renders, **Then** it has the `primary` border and `foreground-bright` text; the other chips have the plain chip style of `Main.dc.html`.
4. **Given** a chip, **When** the user hovers it, **Then** a close mark shows on it; clicking the close mark closes that terminal.
5. **Given** a terminal whose foreground program is not the shell itself, **When** the user closes it, **Then** a dialog in the style of `013-dialogs` asks "Close terminal? <program> is still running." with Cancel and Close; with only the shell at its prompt the terminal closes without asking.
6. **Given** the last terminal is closed, **When** the Terminal tab stays selected, **Then** the body shows "No terminal" in `muted` with a "New terminal" button, and nothing is started until the user presses it or "+".
7. **Given** many terminals, **When** their chips do not fit the bar, **Then** the chips scroll horizontally and the active chip is kept in view.
8. **Given** the Chat tab, a file tab or another center tab is selected, **When** terminals are running, **Then** they keep running and keep reading output in the background.

---

### User Story 4 - Scrollback, selection, copy and paste (Priority: P2)

The developer scrolls back through long output and copies parts of it.

**Why this priority**: Reading and copying output is daily use; needed to work with agent output.

**Independent Test**: Run `seq 1 20000`, scroll up to the start of what is kept, select across lines, copy, and paste into the editor.

**Acceptance Scenarios**:

1. **Given** output longer than the screen, **When** the user scrolls with the wheel or trackpad or presses Page Up/Down (⌘Home/⌘End to the ends) on macOS or Shift Page Up/Down (Shift Home/End) on Linux, as in VS Code, **Then** earlier lines show, up to 10,000 lines back. In a full-screen program (alternate screen) those keys reach the program instead.
2. **Given** the user has scrolled back, **When** new output arrives, **Then** the view stays where it is; when the user types, it jumps back to the bottom.
3. **Given** a full-screen program that asks for mouse events, **When** the user scrolls or clicks, **Then** the events go to the program; with Shift held, they select text instead.
4. **Given** the user drags across text, **When** they release, **Then** the text is selected and highlighted; a double click selects a word and a triple click a line.
5. **Given** a selection, **When** the user presses Cmd C on macOS or Ctrl Shift C on Linux, **Then** the text goes to the clipboard with wrapped lines joined and trailing blanks removed.
6. **Given** text on the clipboard, **When** the user presses Cmd V on macOS or Ctrl Shift V on Linux, **Then** it is sent to the program, as a bracketed paste when the program asked for it.
7. **Given** Cmd C on macOS with no selection, **When** pressed, **Then** nothing is sent to the program (Ctrl C still interrupts).

---

### User Story 5 - A program that ends (Priority: P2)

The shell or a program started in the terminal exits or fails to start.

**Why this priority**: Exits happen all the time; the developer must see what happened and not lose the output.

**Independent Test**: Type `exit 3` in a terminal; set the shell setting to a missing program and press "+".

**Acceptance Scenarios**:

1. **Given** a terminal whose shell exits, **When** it exits with code 0, **Then** the terminal closes and its chip goes away.
2. **Given** a terminal whose shell exits with another code or a signal, **When** it exits, **Then** the chip stays, the output stays, and a last line in `muted` says "Process exited with code N"; pressing Enter closes the terminal.
3. **Given** a shell setting that names a program that cannot be started, **When** a terminal starts, **Then** a message names the program and the reason, and no chip is added.

---

### User Story 6 - Choosing the shell (Priority: P3)

The developer prefers fish, nushell or a shell with arguments.

**Why this priority**: The login shell is right for most people; the override is for the rest.

**Independent Test**: Set `[terminal] shell = "/bin/bash"` with `args = ["--norc"]` in user settings, press "+", and run `echo $0`.

**Acceptance Scenarios**:

1. **Given** no `[terminal]` setting, **When** a terminal starts, **Then** it runs the user's own shell as a login shell, the first of these that exists and can be run: `$SHELL`; the account's login shell; then the first installed of zsh, bash and fish (as listed in `/etc/shells`, else found on `PATH`); `/bin/sh` only when none of them is there. A user whose shell is zsh therefore gets zsh with their `.zshrc`, also when Coris was started from the Dock or a desktop launcher without `$SHELL`.
2. **Given** `[terminal] shell` and `args` in user settings, **When** a terminal starts, **Then** that program runs with those arguments; a bare name (`fish`) is looked up on `PATH`.
3. **Given** a `[terminal]` setting in a workspace file or in a project's `.coris/settings.toml`, **When** a terminal starts, **Then** it is ignored and the user setting or the default applies, so a repository cannot choose the program Coris runs.
4. **Given** the setting changes, **When** a terminal is already running, **Then** it keeps running; only new terminals use the new value.

### Edge Cases

- A program that floods output (`yes`, `cat` of a large log) keeps the window responsive: input, tab switches and scrolling still work while it runs, and Ctrl C stops it.
- Closing the window or quitting with terminals running: each shell gets a hang-up signal and, as its terminal closes, the programs in its foreground get one from the system; Coris does not wait for them. When any terminal has a program other than its shell in the foreground, quitting first asks once, "Quit Coris? 1 terminal has a running program." or "Quit Coris? N terminals have a running program.", with Cancel and Quit.
- Removing the folder a terminal started in (`001` remove folder) keeps the terminal running; it is a plain process with its own working directory.
- A terminal started in a workspace with no folder starts in the user's home directory.
- Very long lines wrap at the grid width and rewrap when the width changes.
- Bell (BEL) does nothing visible in this feature.
- The program sets a window title (OSC 0/2): ignored for the chip, which follows the foreground program name.
- Two Coris windows each have their own terminals; closing one window does not touch the other's.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The Terminal tab MUST show the terminal bar of `Main.dc.html` with one chip per running terminal and "+", and the body of the active terminal.
- **FR-002**: Selecting the Terminal tab with no terminal yet MUST start one; after the last terminal is closed, nothing MUST start until the user asks.
- **FR-003**: Each terminal MUST run its program in its own pseudo-terminal with `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Coris` and `TERM_PROGRAM_VERSION` set to Coris's version, and the rest of the environment inherited from Coris's; `LANG=en_US.UTF-8` is set only when none of `LANG`, `LC_ALL`, `LC_CTYPE` is set.
- **FR-004**: The terminal MUST support the xterm behaviour agent CLIs and full-screen programs need: the alternate screen, 256 and 24-bit colours, text styles, cursor keys in both modes, bracketed paste, mouse reporting, focus reporting, and wide and combining characters.
- **FR-005**: Keyboard input, input method composition and paste MUST reach the program of the active terminal when the terminal has focus; Coris's own shortcuts that would take a key the program needs (Ctrl letters) MUST NOT fire while the terminal has focus, except the platform copy and paste chords of User Story 4 Clear (Ctrl+K on Linux, `067`) and, from `071`, Find (Ctrl+Shift+F on Linux), Split Terminal (Ctrl+Shift+5) and, only in a split, the two keys that move between its terminals (Alt+Left and Alt+Right on Linux).
- **FR-006**: The grid MUST follow the size of the body; every size change MUST be passed to the program.
- **FR-007**: Each terminal MUST keep 10,000 lines of scrollback; scrolling, selection by drag, word and line, and copy and paste MUST work as in User Story 4.
- **FR-008**: Several terminals MUST run at once, keep running in the background, and be switched by their chips; chips MUST show the foreground program name.
- **FR-009**: Closing a terminal with a program other than the shell in the foreground MUST ask first; closing one at the shell prompt MUST NOT. Quitting or closing the window MUST ask once when any terminal has such a program.
- **FR-010**: A shell that exits with 0 MUST close its terminal; any other exit MUST keep the output and say how it ended.
- **FR-011**: The shell MUST come from `[terminal] shell` and `args` in the user settings layer only; workspace and project layers MUST NOT set them (constitution III).
- **FR-012**: Starting a folder, workspace or the app MUST NOT start a terminal; a terminal starts only when the user selects the Terminal tab with none running (or none of the selected session's, `012` US1), presses "+" or "New terminal" (constitution III).
- **FR-013**: Terminal output and input MUST NOT be logged or sent anywhere (constitution IV).
- **FR-014**: The pseudo-terminal, the screen state and the exit handling MUST live in `coris_terminal`, with no GPUI dependency, and the terminal library's types MUST NOT appear in its public API (constitution I, V).
- **FR-015**: Sizes, colours, spacing and labels MUST come from `shoaldev/shoal-design` @ `fc62caf`; where the design has no value (close mark on a chip, the exit line, "No terminal", the close dialog), the existing chip, `muted` text and `013-dialogs` styles MUST be reused.
- **FR-016**: Terminals MUST NOT be restored when a workspace is reopened. Nothing about terminals is saved in the layout.
- **FR-017**: A new terminal MUST start in the selected session's folder or worktree (`012` US1); with no session, or its directory gone, in the folder that holds the active editor tab's file, else the workspace's first folder, else the home directory.
- **FR-018**: With no `[terminal] shell` setting, a terminal MUST run the user's own shell, in the order of User Story 6 scenario 1, and MUST NOT fall back to `/bin/sh` while zsh, bash or fish is installed.

### Key Entities

- **Terminal**: an id, the program and arguments it was started with, its working directory, its pseudo-terminal, its screen (grid, cursor, modes) and scrollback, its size, and its state (running, exited with a code or signal).
- **Terminal list**: the ordered terminals of a window and which one is active.
- **Terminal settings**: the shell program and its arguments, user layer only.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `claude` starts, renders its interface and completes a prompt with one approved tool call inside a Coris terminal, with no visual difference that hides information compared with the same CLI in Terminal.app or a common Linux terminal.
- **SC-002**: Selecting the Terminal tab shows a shell prompt in under 500 ms on the reference machine (with a shell that starts in under 200 ms on its own).
- **SC-003**: A key press shows its echo in the next frame at a 60 Hz display (checked by hand, quickstart).
- **SC-004**: While a program writes 100 MB of text, the window stays responsive: switching tabs and pressing Ctrl C take effect within 200 ms.
- **SC-005**: The xterm conformance checks in the test set (colours, alternate screen, cursor movement, wide characters, bracketed paste, resize) pass for 100% of cases.
- **SC-006**: Opening a folder or a workspace starts no process; a terminal process runs only after a user action (checked with a process listing in the quickstart).
- **SC-007**: Compared with `Main.dc.html` @ `fc62caf` at 1440×900, the terminal bar and the body padding, font and line height match in position, size and colour.

## Assumptions

- The pseudo-terminal and the emulation come from the crates `docs/ARCHITECTURE.md` names for M3 (`portable-pty`, `alacritty_terminal`); the UI draws the grid itself.
- The One Dark Pro terminal palette (ANSI 16) is added to the theme; the design has no terminal palette of its own.
- The font, font size (13), line height (21), cursor (a block the size of one cell; hollow when the terminal is not focused) and scrollback (10,000) are constants until a terminal settings page exists.
- On macOS, Option types characters (it is not Meta), as in VS Code's default.
- Keyboard shortcuts to show the Terminal tab and open a new terminal (Ctrl \` and Ctrl Shift \`, as in VS Code) are added to the keymap with the other center-column actions.
- The agents' CLIs handle their own login and credentials (constitution IV); Coris only runs them.
- Windows is not supported (constitution: macOS and Linux); nothing here should make it harder (no hard-coded `/bin/sh` beyond the last fallback on Unix).

## Deviations

| Design | This spec | Why |
|---|---|---|
| Chips "claude" and "zsh" are sample names | Chips name each terminal's foreground program | Real terminals. |
| "Same session as Chat, shown as the raw CLI" on the right of the bar | Shown | Resolved by `012-main-window-controls` (US1): the Terminal tab resumes the chat session in its agent's CLI. |
| Prompt line "api agent/refund $" | The shell's own prompt | The prompt belongs to the user's shell configuration. |
| Chips hold a program's name only | The name of the folder the shell is in now follows it in `muted`; the tooltip has the full paths of the program and the folder | User feedback: several shells are told apart by their folder, as in VS Code. |
| The bar is above the terminal | A right-click on it offers "Move Tabs Left / Right / Top / Bottom" (not the side it is on); saved as `terminal.tabs_location` in user settings. Left and right, the chips are a 180 wide column | User feedback, after VS Code's "Move Tabs". |
| No close mark on chips | A close mark on hover | Terminals must be closable; the design shows none. |
| Prompt icons (Powerline, Nerd Font) | Drawn with an installed Nerd Font as fallback when the mono font lacks them | Prompts such as starship and powerlevel10k use them; without a fallback they show as empty boxes. |
| Cursor block 8 × 16 | A block the size of one cell | The design's block is the cell at 13/21 in its font; a fixed size would misalign with other fonts and wide characters. |
