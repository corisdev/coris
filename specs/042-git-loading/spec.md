# Feature Specification: Loading for git calls

**Feature Branch**: `feat/042-git-loading` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Implemented

**Input**: User feedback: the Changes buttons need a loading state; every action that talks to a remote must show that it is running.

**Design reference**: `corisdev/coris-design` @ `c1a87b0`. The design draws no loading state; the Deviations section lists the change.

## Clarifications

### Session 2026-12-16

- Q: Which calls talk to a remote? → A: Sync (pull and push), Publish Branch and Push Branch, Fetch (Git Graph), and a remote's Fetch and Prune (Settings › Git).
- Q: What shows? → A: as VS Code's Source Control: a progress bar under the repository header while a call the user started runs; the button that started the call spins and says what it does; the status bar names a running remote call wherever the user is.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Changes shows a running call (Priority: P1)

- **Given** a git call the user started running in a repository, **Then** a thin bar slides under its header in Changes, the Commit / Sync Changes / Publish Branch button and the header's Commit icon are disabled until it ends.
- The status Coris reads again on its own (the window gains focus, files change) shows no bar.
- The primary button's own call spins in it with "Committing…", "Synchronizing Changes…" or "Publishing Branch…".
- The header's Sync icon turns while Sync runs (as before).

### User Story 2 - Remote calls show everywhere (Priority: P1)

- While Sync, Push Branch, Publish Branch, Fetch or a remote's Fetch / Prune runs, the status bar shows a turning sync icon and "Synchronizing Changes…", "Pushing <branch>…", "Fetching…", "Fetching <remote>…" or "Pruning <remote>…". A local call shows nothing there.
- The Git Graph's Fetch and Settings › Git's Fetch and Prune loaders turn instead of standing still.

## Deviations from the design

- Loading states follow VS Code's Source Control: the progress bar, the spinning button and the status bar entry.

## Requirements

- **FR-001** A repository block records the running call (`Running`), replacing the fetching and syncing flags.
- **FR-002** Window tests: Publish Branch and Sync show their running label, disable the button and run the progress bar until the push ends; the status bar names a running fetch and push and not a local call; a status read on its own shows no progress bar, Refresh does.
