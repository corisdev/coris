# Feature Specification: The coris command

**Feature Branch**: `feat/058-coris-command` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-21

**Status**: Draft

**Input**: User description: "Install Coris in PATH to open folders with `coris .`, as VS Code does with `code`." Covers: installing and removing the command from inside Coris, what a path given to the command opens when Coris is already running, the command's options, `--wait` for git's editor, and the command inside Coris's own terminals.

**Design reference**: `corisdev/coris-design` @ `6b4f3c2`

**Screens**: `screens/CommandLine.dc.html` (cards 1 to 9), `screens/CommandPalette.dc.html` (the Install command), `screens/SettingsGeneral.dc.html` and `screens/SettingsGeneralWorkspace.dc.html` ("Command line · user only"), `screens/MenuBar.dc.html` (note on the macOS Coris menu)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Relation to other specs

- `001-app-shell`: `coris <folder or .coris-workspace file>` opens that path when Coris starts. This spec keeps it and extends it to a Coris that is already running, to files and to options.
- `014-settings-general`: the General page gains the section "COMMAND LINE · USER ONLY". It shows the state of this computer and writes no setting.
- `018-editor`: files open in its tabs, with its refusals (binary, over 5 MiB, not UTF-8).
- `020-terminal`, `027-agent-sessions`: Coris's terminals and the agents get the command on their `PATH`.
- `035-menu-bar`: FR-006 gains "Install Command Line Tool…" in the macOS Coris menu.
- `036-multi-window`: "a workspace is open in at most one window" (FR-004) decides which window a folder goes to. Its FR-008, "A path given on the command line MUST open in one window", stays for a Coris that is starting.
- `056-install-script`: the script makes the link `~/.local/bin/coris` on both systems. This spec recognizes that link and does not change the script.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open a folder from a terminal (Priority: P1)

A developer is in a repository in their terminal, types `coris .`, and Coris shows that folder, whether or not it was running. The terminal is free again at once.

**Why this priority**: it is the request. A user of the install script (`056`) already has the command, so this story has value before anything else here is built.

**Independent Test**: with the command on `PATH`, run `coris .` in folder A with Coris closed, again in A, then in folder B: one window on A opens, the same window comes to the front, then a second window on B opens. Only one Coris runs.

**Acceptance Scenarios**:

1. **Given** Coris is not running, **When** the user runs `coris .`, **Then** Coris starts with that folder in one window, the command returns to the prompt and prints nothing, and closing the terminal does not close Coris.
2. **Given** a window already shows that folder, **When** the user runs `coris .`, **Then** that window comes to the front unchanged, and no other window opens.
3. **Given** Coris runs with other folders open, **When** the user runs `coris .`, **Then** the folder opens in a new window, and the other windows are unchanged.
4. **Given** Coris runs and its last active window shows the welcome screen, or it runs on macOS with no window, **When** the user runs `coris .`, **Then** the folder opens in the welcome window, or in a new window when there is none.
5. **Given** any of these, **When** the folder opens, **Then** nothing in it runs and it is not trusted by being opened this way (constitution III).
6. **Given** a path that does not exist, **When** the user runs `coris <path>`, **Then** the command names the path on the error output and exits with a failure, and no window opens or changes.
7. **Given** no path, **When** the user runs `coris`, **Then** Coris starts as from its icon, or its last active window comes to the front when it is running.

---

### User Story 2 - Install the command from Coris (Priority: P1)

A macOS user who downloaded the app has no `coris` in their terminal. They open the command palette, type "shell" and install it, as they do in VS Code.

**Why this priority**: without it, only users of the install script have the command.

**Independent Test**: on a Mac with `Coris.app` in `/Applications` and no `coris` on `PATH`, run the Install command, give the password, open a new terminal and run `coris .`. Then run the Uninstall command; a new terminal no longer finds `coris`.

**Acceptance Scenarios**:

1. **Given** the command is not installed, **When** the user types "shell" in the palette's command mode, **Then** it lists "Shell Command: Install 'coris' command in PATH"; when the command is installed and Coris may remove it, it lists "Shell Command: Uninstall 'coris' command from PATH" instead.
2. **Given** macOS, **When** the user runs Install from the palette, Settings or Coris › Install Command Line Tool…, **Then** a dialog "Install the 'coris' command?" says that Coris will create `/usr/local/bin/coris` and that macOS asks for a password next, with Cancel and Continue.
3. **Given** that dialog, **When** the user presses Continue, **Then** the system's own password dialog shows, and once it is accepted `/usr/local/bin/coris` starts this copy of Coris. Coris never sees the password.
4. **Given** the system's dialog, **When** the user cancels it, **Then** nothing changes and no error shows.
5. **Given** Linux, **When** the user runs Install, **Then** `~/.local/bin/coris` starts this copy of Coris, with no dialog and no password.
6. **Given** the install succeeded, **When** it ends, **Then** a notification reads "Shell command 'coris' installed in PATH." with "Open a new terminal, then run coris . in any folder.", "Copy “coris .”" and OK.
7. **Given** Linux and a login shell whose `PATH` lacks `~/.local/bin`, **When** the install ends, **Then** the notification is a warning instead, "Installed in ~/.local/bin, which is not in your PATH.", with the line to add for the user's shell and "Copy line"; Coris edits no shell file.
8. **Given** a fresh Coris, **When** it starts for the first time, **Then** it does not offer the install by itself.

---

### User Story 3 - See and change the state in Settings (Priority: P2)

The General page says whether the command is installed, where, and offers the one action that applies.

**Why this priority**: the palette is enough to install; Settings is where a user checks or removes it.

**Independent Test**: open Settings › General before and after an install; the row, its hint and its button match the state each time.

**Acceptance Scenarios**:

1. **Given** the General page, **When** it renders, **Then** "COMMAND LINE · USER ONLY" follows "UPDATES AND PRIVACY · USER ONLY", with one row "`coris` command in PATH"; at the Workspace and folder scopes it is locked like the other user-only sections (`014`).
2. **Given** the command starts this copy of Coris and Coris may remove it, **When** the row renders, **Then** its hint is "Installed at <path>", with "Installed" in `success` and an Uninstall button.
3. **Given** the command is not installed, **When** the row renders, **Then** its hint is "Open folders from a terminal with coris .", with an Install button.
4. **Given** the link made by the install script, or a package (`managed-by-package-manager`, `045`), **When** the row renders, **Then** its hint is "Installed by the installer · <path>" with no Uninstall button.
5. **Given** the page is open, **When** the command is installed or removed elsewhere, **Then** the row is right the next time the page is shown or its window is activated.

---

### User Story 4 - Another copy, or a broken link (Priority: P2)

A developer who moved the app, or has two copies, is told which one `coris` starts and can point it at this one.

**Why this priority**: a stale link fails in the terminal with a message that does not say why.

**Independent Test**: install from one copy, start a second copy and run Install: the Replace dialog names both. Delete the first copy and start the second: one notification offers Reinstall.

**Acceptance Scenarios**:

1. **Given** the link starts another copy of Coris, **When** the user runs Install, **Then** a dialog "'coris' already points to another copy" shows where the link points and this copy's place, with Cancel and Replace; Cancel changes nothing.
2. **Given** something other than a link to Coris at that path, **When** the user runs Install, **Then** it is left as it is, and an error names the path.
3. **Given** a link made by Coris whose target is gone, **When** Coris starts, **Then** one notification reads "The 'coris' command points to a copy that is gone." with Not now and Reinstall; after either choice, or closing it, it does not show again for that same link.
4. **Given** the link still starts a Coris, **When** Coris starts, **Then** nothing shows and nothing changes.
5. **Given** Coris replaced itself in an update (`045`, `056`), **When** the user runs `coris`, **Then** the new version starts, with no reinstall.

---

### User Story 5 - Files, several folders and options (Priority: P2)

A developer opens a file at a line, puts two folders in one workspace, or chooses the window, with the options they know from VS Code's `code`.

**Why this priority**: these make the command useful daily, after the plain folder works.

**Independent Test**: run each line of `coris --help` once against a running Coris and compare the result with the table in FR-006.

**Acceptance Scenarios**:

1. **Given** a window whose workspace contains `src/main.rs`, **When** the user runs `coris src/main.rs:42`, **Then** the file opens as a tab in that window with the cursor on line 42, and the window comes to the front.
2. **Given** no window contains the file, **When** the user runs the same command, **Then** the file opens in the last active window that shows a workspace; when there is none, its containing folder opens in a window as in User Story 1 and the file opens there.
3. **Given** two folders, **When** the user runs `coris api web`, **Then** one window shows both, in that order.
4. **Given** a `.coris-workspace` file, **When** the user runs `coris shop.coris-workspace`, **Then** that workspace opens as from File › Open Workspace from File….
5. **Given** `-r`, **When** the user opens a folder not yet open, **Then** it replaces the last active window's workspace, after that window's usual questions about unsaved files and running sessions.
6. **Given** `-n` and a folder that is already open, **When** the command runs, **Then** its window comes to the front; `036` FR-004 allows no second one.
7. **Given** `-a ../infra`, **When** the command runs, **Then** the folder is added to the last active window's workspace, as Add Folder to Workspace… does.
8. **Given** `-d a.rs b.rs`, **When** the command runs, **Then** a comparison tab opens with `a.rs` on the left and `b.rs` on the right.
9. **Given** an unknown option, or options that exclude each other (`-n` with `-r`), **When** the command runs, **Then** it says so on the error output, exits with a failure and opens nothing.
10. **Given** `--help` or `--version`, **When** the command runs, **Then** it prints the text and starts no window, whether or not Coris runs.

---

### User Story 6 - Coris as git's editor (Priority: P2)

A developer sets `git config --global core.editor "coris --wait"`; `git commit` opens the message in Coris and goes on when the tab is closed.

**Why this priority**: it is the most common use of `code --wait`, and nothing else in Coris covers a commit started in an outside terminal.

**Independent Test**: with that configuration, run `git commit` in an outside terminal, write a message, save and close the tab; the commit is made with that message.

**Acceptance Scenarios**:

1. **Given** `coris --wait <file>`, **When** the file opens, **Then** the command does not return, and the tab shows a bar with the text "A terminal is waiting for this tab" and "Close and continue"; for git's own message files the bar names git ("git commit is waiting for this tab").
2. **Given** that tab, **When** the user presses "Close and continue", **Then** the file is saved, the tab closes and the command exits with success.
3. **Given** that tab, **When** the user closes it any other way, **Then** the usual question about unsaved changes is asked, and the command exits with success once the tab is closed.
4. **Given** several files with `--wait`, **When** they open, **Then** the command returns when the last of their tabs is closed.
5. **Given** a waiting command, **When** Coris quits normally, **Then** the command exits with success, as the tabs were closed; **when** Coris ends unexpectedly, **Then** the command exits with a failure.
6. **Given** a waiting command, **When** the user interrupts it in the terminal, **Then** the tab stays open and its bar goes away.

---

### User Story 7 - Inside Coris's own terminals (Priority: P3)

In a Coris terminal, and in the shell an agent uses, `coris README.md` opens the file in the window the command runs in, with nothing installed (except where the shell's own login files replace `PATH`, FR-017).

**Why this priority**: a convenience on top of the command; the window it acts on is the only new behavior.

**Independent Test**: with no `coris` installed and two windows open, run `coris README.md` in a terminal of the window behind; the file opens in that window, not in the last active one.

**Acceptance Scenarios**:

1. **Given** the command is not installed, **When** the user runs `coris --version` in a Coris terminal, **Then** it answers with the version of the Coris the terminal belongs to, even when another copy is on the user's `PATH`.
2. **Given** a terminal in window 1, **When** `coris <file>`, `-a` or `-r` runs there, **Then** it acts on window 1, whichever window was active last.
3. **Given** a terminal in window 1, **When** `coris <folder>` runs there without an option, **Then** the rules of User Story 1 apply.
4. **Given** an agent runs the command, **When** a file opens, **Then** the tab opens without taking the keyboard focus from what the user is typing; the agent's permission rules apply to the command as to any other.

### Edge Cases

- Two `coris` commands at the same moment with Coris closed: one Coris starts, and both paths open.
- Coris is starting or showing its startup questions when the command runs: the path opens when it is ready; the command does not fail for that.
- Coris is showing "Quit Coris?" when the command runs: the path opens if the user cancels; if Coris quits, the command starts it again.
- Coris does not answer within 10 seconds: the command says so and exits with a failure. It never starts a second Coris on the same data.
- A different version is running (the app was replaced on disk and not restarted): the command still opens the path in it, or says that Coris must be restarted.
- Another user of the computer runs their own Coris: the command reaches only the Coris of the user who runs it.
- No graphical session (SSH, a console) and Coris is not running: the command says that Coris needs a desktop and exits with a failure. Opening a remote folder is out of scope.
- Linux with Wayland: the desktop decides whether a window may come to the front when another program asks. Where it refuses, the window is marked as wanting attention and the path still opens (research R7).
- `--wait` without a file: an error, since there is no tab to wait for.
- A path with spaces or non-UTF-8 bytes, a link to a folder, or a relative path: resolved against the terminal's folder; a link and its target are the same folder for "already open".
- A file whose name ends in `:42` exists: that file opens; the line suffix is read only when no file has the whole name.
- The line is beyond the end of the file: the cursor goes to the last line.
- A file the editor refuses (`018`): the editor's message shows in the window; with `--wait` the command exits with a failure.
- `/usr/local/bin` does not exist (a Mac with Apple silicon and no developer tools): the install creates it in the same step.
- Coris runs from a disk image, a translocated place or a source build: Install says to move Coris to Applications first, or that this build cannot be installed, and changes nothing.
- The install script's link and one made by Coris both exist: the one found first on the login shell's `PATH` is the one the row describes.

## Requirements *(mandatory)*

### Functional Requirements

**Opening paths**

- **FR-001**: `coris [options] [paths…]` MUST open its paths in the Coris already running for this user, and start Coris only when none runs. At most one Coris per user data folder MUST result, also when commands run at the same moment.
- **FR-002**: The command MUST return as soon as Coris has accepted the paths, print nothing on success, and exit with 0; on failure it MUST name the reason on the error output and exit with another code. Coris MUST NOT depend on the terminal that started it.
- **FR-003**: A folder or workspace file already open MUST bring its window to the front (`036` FR-004). Otherwise it MUST open in the last active window when that shows the welcome screen, else in a new window.
- **FR-004**: A file MUST open in the window whose workspace contains it (the last active one when several do), else in the last active window with a workspace, else with its containing folder in a window. `<file>:<line>` and `<file>:<line>:<column>` MUST place the cursor.
- **FR-005**: Several folders MUST open together as one workspace in the order given. When one of them is already open as a workspace, the others MUST be added to that window. Files given with folders MUST open in that window.
- **FR-006**: The options MUST be:

  | Option | Effect |
  |---|---|
  | `-n`, `--new-window` | Always a new window, except for a workspace already open (FR-003) |
  | `-r`, `--reuse-window` | The folder replaces the last active window's workspace, after its usual questions |
  | `-a`, `--add <folder>` | Adds the folder to the last active window's workspace; prints "Added <folder> to <workspace>." |
  | `-d`, `--diff <a> <b>` | Compares two files in a tab |
  | `-w`, `--wait` | Returns when the tabs of the given files are closed |
  | `-v`, `--version` | Prints `coris <version>`, as today |
  | `-h`, `--help` | Prints the usage of card 6 |

  `--` MUST end the options, so that a path may start with `-`.
- **FR-007**: Opening through the command MUST have the rights of the same action in the window and no more: it MUST NOT run anything from a folder, trust it, start a session or answer a question for the user.
- **FR-008**: Only programs of the same user MUST be able to reach the running Coris this way, and only to do what FR-006 lists.

**Installing**

- **FR-009**: Install MUST make a link that starts the running copy: `/usr/local/bin/coris` on macOS, `~/.local/bin/coris` on Linux. It MUST replace only a link that starts, or started, a Coris, and MUST ask first when that is another copy that still exists.
- **FR-010**: On macOS Coris MUST ask in its own dialog first, then through the system's password dialog only when the folder is not writable by the user. It MUST NOT see, store or log the password (constitution IV). A cancelled dialog MUST change nothing and show no error.
- **FR-011**: Uninstall MUST remove only a link made by Coris that starts this copy, asking for the password where the install did. The links of the install script and of packages MUST NOT be removed.
- **FR-012**: Install and Uninstall MUST be in the palette under the names of User Story 2; Install MUST also be in Settings › General and, on macOS, in the Coris menu as "Install Command Line Tool…", disabled while installed.
- **FR-013**: The result MUST be a notification with the texts of card 3. Whether the folder is on `PATH` MUST be read from the user's login shell, not from Coris's own environment. Coris MUST NOT edit shell files.
- **FR-014**: The state (installed, not installed, installed by the installer, another copy, target gone, something else) MUST be computed from the files at the time it is shown, never from a remembered value. Tests: a table of link targets and their states.
- **FR-015**: At start Coris MUST check its own link without blocking the window, and show the notification of User Story 4 at most once for a given broken link.

**Waiting and Coris's terminals**

- **FR-016**: While a command waits on a tab, the tab MUST show the bar of card 8, and lose it when the command ends or is interrupted. A waiting command MUST NOT keep Coris from quitting.
- **FR-017**: In terminals and agents started by Coris, `coris` MUST be on `PATH` with nothing installed, except where the shell's own login files replace `PATH`. Whichever copy's `coris` the shell finds there, that same Coris MUST answer, and the command MUST act on the window it belongs to.
- **FR-018**: `docs/ARCHITECTURE.md` MUST describe how the command reaches the running Coris, and the README MUST show `coris .` and how to install the command on macOS.

### Key Entities

- **Command link**: where it is, what it points to, and the state of FR-014.
- **Open request**: the folder the command ran in, the paths with their lines, the options and, inside Coris, the window it came from.
- **Waiting command**: the tabs it waits for; it ends when they are closed or the command is interrupted.

## Deviations

| Where | The design | This spec | Why |
|---|---|---|---|
| Card 7, a folder inside an open workspace | Goes to that workspace's window, with the folder shown in the Explorer | Opens in its own window | `036` User Story 3.2: a workspace file and one of its folders are different workspaces, each with its own sessions. The same card also asks for the rules of File › Open Folder. |
| Card 7, a path that does not exist | Opens as a new, unsaved file | An error in the terminal | `018-editor` has no tab for a file that is not on disk. |
| Card 6, `coris -` | Reads the input into a new tab | Not built | The same reason. |
| Card 5, a link made by a Linux package | "Installed by the installer" | The same text, only for the install script's link and `managed-by-package-manager` | The project no longer makes Linux packages (`056`). |
| Settings row | "Details" link | Not built | It leads to the design board, not to a screen of Coris. |
| Card 8, the bar's text | "git commit is waiting for this tab" | The same for git's files, a general text for others | `--wait` works for any program. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A user who knows VS Code's `code` installs the command from a new `Coris.app` and opens a folder with it in under 1 minute, without reading documentation.
- **SC-002**: With Coris running, the folder's window is in front within 1 second of pressing Enter in the terminal, in 95 of 100 runs, on macOS and on Linux with X11.
- **SC-003**: In 100 runs of two commands at the same moment with Coris closed, exactly one Coris runs and both folders are open every time.
- **SC-004**: `git commit` and `git rebase -i` started in an outside terminal are completed through Coris on macOS and Linux, with no step besides setting git's editor.
- **SC-005**: No install, replace or uninstall changes a file other than the one link, in every state of FR-014.

## Assumptions

- The macOS link goes in `/usr/local/bin`, as VS Code's does, because `~/.local/bin` is not on the default `PATH` of macOS. The install script keeps `~/.local/bin` (`056`), which needs no password.
- "Last active window" is the window that had the focus last, also when another program is in front.
- The command is the app's own program (research R1), so `056`'s assumption that the link points at it holds.
- A debug build keeps its data in a folder of its own, so that it can run beside an installed Coris (research R3).
- A Coris from before this spec does not know the command: until it is closed once after the update, "at most one Coris" cannot be kept.
- A new window is the default for a folder, with no setting to change it.
- Windows, `coris://` links and folders on another computer are out of scope.
