# Feature Specification: Workbench feedback (Git Graph fetch, new session draft, Explorer, Linux menus)

**Feature Branch**: `feat/043-workbench-feedback` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Implemented

**Input**: User feedback: the Git Graph's update button is a cloud download with a spinner while it runs; a new session's draft takes pasted images and lists the agent's skills; opening a file reveals it in the Explorer; a workspace opens with its folders closed; Linux gets menus.

**Design reference**: `shoaldev/shoal-design` @ `c1a87b0`. The Deviations section lists the changes.

## Clarifications

### Session 2026-12-16

- Q: Linux menus? → A: a menu bar drawn in the title bar, as VS Code's custom title bar, on Linux and Windows. This replaces `035` FR-005 and User Story 1 there; macOS keeps the system menu bar.
- Q: Skills in the draft? → A: the draft starts its agent early: the agent starts and opens a session in the chosen folder without a prompt, so the commands and skills it offers there are listed before the first message. This replaces `027` FR-025 ("no adapter starts"). Only in a trusted folder, as starting an agent runs the folder's own setup (hooks).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Git Graph fetch (Priority: P2)

- The Fetch button is a cloud download; while it runs a small loader turns at its corner and the status bar says "Fetching…" (`042`).

### User Story 2 - New session draft (Priority: P1)

- Pasting an image or a copied file into the draft's task attaches it with a remove mark: an image as a thumbnail, a file as a chip with its size; the first message sends it with the task. Attachments alone can be sent.
- In a trusted folder, with a chat agent chosen, the draft starts that agent and opens a session there without a prompt; a slash then lists the commands and skills it offers. The warm session is closed when the draft goes away; the agent process stays for the session. In an untrusted folder nothing starts and the slash lists what the agent last offered there, as before.

### User Story 3 - Explorer (Priority: P1)

- Opening or switching to a file, from anywhere, opens the Explorer's folders down to it, selects it and scrolls to it (VS Code's `explorer.autoReveal`).
- A workspace opens with the Explorer as it was closed (user feedback 2026-12-17, replacing "every folder closed"): the open directories, the closed folders and the selection are saved in the layout, with the open file tabs. A directory that is gone is dropped.

### User Story 4 - Menus on Linux and Windows (Priority: P1)

- The title bar shows File, Edit, Selection, View, Go, Session, Git, Terminal, Help at its left, on the welcome screen too. A click opens a menu under its name; while one is open, pointing at another opens it; a click on the open name, a press elsewhere or Esc closes it.
- Rows are the items handed to the platform: check marks, separators, submenus (opening on the right), the keymap's keys; an item whose action has no handler on the focus path is disabled. A click runs the item's action and closes the menu.

## Deviations from the design

- Linux and Windows draw the menus in the title bar (design `2a56330` draws none).
- The draft starts its agent before the first message (`027` FR-025).

## Requirements

- **FR-001** Window tests: the draft's pasted image goes with the first message; the draft lists the warm session's commands without a prompt sent, and starts nothing in an untrusted folder; opening a file reveals it; the reopened workspace shows the folders open and closed as they were; the menu bar opens menus, runs an item, opens a submenu and closes on Esc and on its name.
