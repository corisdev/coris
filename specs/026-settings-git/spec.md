# Feature Specification: Git settings page

**Feature Branch**: `feat/026-settings-git`

**Created**: 2026-12-12

**Status**: Implemented

**Input**: The new Settings page "Git" and the gear at the end of the Git Graph toolbar. Depends on `007-settings` and `005-git-graph`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (synced 2026-12-13: its screens changed since `26e4c8c` only in the shared chrome — sessions sidebar `ec65498`/`4ec2942`/`f8046e5`, command center `de6c5d2`, Tasks and Timeline icons `51bedab`, menu labels `b0b3d17` — owned by `027`, `003`, `008`, `033`, `034`, `035`) Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

**Screens**: `screens/SettingsGit.dc.html`, `screens/Settings.dc.html` (navigation entry), `screens/SourceControl.dc.html` (the gear)

## Scope

- A "Git" page in Settings, between Permissions and Appearance, with the scope chips of General.
- **Graph** settings, layered User → Workspace → folder with the dot, "From User" and Reset pattern of General: initial branches, show stashes, show tags, include reflog-only commits, first parent only. The Git Graph reads them (`024-graph-stashes-tags` for stashes and tags).
- Per repository only (dimmed with a lock and "Pick a folder to edit" at User and Workspace scope): **User details** (`user.name`, `user.email`, inherited from the global Git config or set for the repository, with Remove), **Remotes** (fetch and push URLs, fetch, prune, edit, delete, Add remote), **Issue linking** and **Pull request creation**.
- User details and remotes are written to the repository's `.git/config`; the Graph keys to the existing settings layers, at a folder `<folder>/.coris/settings.json` (the design's `.boron/settings.toml` is a name and format left from before the rebrand; research R1).
- "Saved as" shows where a value will be written.
- The gear of the Git Graph toolbar opens this page at the folder being viewed.

## User Scenarios & Testing

1. **Given** Settings, **When** it opens, **Then** the navigation lists General, Agents, Permissions, Git, Appearance, Keymap.
2. **Given** the folder scope, **When** the user changes "First parent only", **Then** the Git Graph reloads showing only first-parent history.
3. **Given** User scope, **When** the page shows User details, **Then** the fields are dimmed with a lock and "Pick a folder to edit".
4. **Given** the gear in the graph toolbar, **When** pressed, **Then** the Git page opens with that repository's folder scope.

## Requirements

- **FR-001**: Writes to `.git/config` MUST go through the git program, not by editing the file.
- **FR-002**: A value the user did not set MUST show where it comes from, as General does.
- **FR-003**: Pull request creation and Issue linking MAY be drawn first and wired later; unwired controls are shown disabled with the reason. *(Pull request creation is wired by `031-agent-drafts`: its four rows write `git.pull_request.*` at the repository folder's scope; "Show status from GitHub" beside them, for the user only, is `074-pull-request-status`. Issue linking stays disabled.)*

## Out of scope

Credentials, signing keys, hooks.
