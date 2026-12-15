# Feature Specification: Sync and Publish on the Commit button

**Feature Branch**: `feat/039-sync-publish-button` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-15

**Status**: Implemented

**Input**: User feedback: when there are commits to pull or push, the Commit button becomes Sync; a branch that is not published shows Publish Branch; both as in VS Code.

**Design reference**: `corisdev/coris-design` @ `a4072bc`. The design draws only the Commit button; the Deviations section lists the change.

## Clarifications

### Session 2026-12-15

- Q: When does the button change? → A: as VS Code's Source Control action button: only when the repository has no change at all (staged or not) and no rebase is in progress. Any change keeps the Commit button.
- Q: Publish to which remote? → A: `origin`, with `-u` (the Push Branch call of `038`).
- Q: The counts? → A: "Sync Changes" then the non-zero counts, behind first: "Sync Changes 1↓ 2↑", from the branch list (`sync_counts`).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Publish and sync from the button (Priority: P1)

- **Given** a clean branch with no upstream, **Then** the button reads "Publish Branch" with the cloud-upload icon; a click pushes it to `origin` with `-u`, and the button becomes a disabled "Commit".
- **Given** a clean branch ahead or behind its upstream, **Then** the button reads "Sync Changes 1↓ 2↑" with the sync icon; a click runs Sync (pull, then push).
- **Given** any change, a conflict, a rebase in progress, a detached HEAD, or a branch even with its upstream, **Then** the button is the Commit button as before.
- The header's Commit icon and Ctrl+Enter still only commit.

## Deviations from the design

- The Commit button turns into Publish Branch or Sync Changes, as VS Code's does.

## Requirements

- **FR-001** `coris_git::commit_action(status, counts)` decides, with unit tests; `CommitAction::Publish` and `CommitAction::Sync` carry the labels.
- **FR-002** A window test with a real repository: publish, then sync.
