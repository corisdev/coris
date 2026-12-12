# Feature Specification: Settings, Permissions page

**Feature Branch**: `feat/015-settings-permissions`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The Permissions page of Settings: the default permission mode for new sessions (Ask, Accept edits, Auto), six agent actions each set to Allow / Ask / Deny, command rules with a scope, trusted folders, and a preview of what is saved. Depends on `007-settings` (the Settings tab, navigation and scope chips); feeds the permission card and mode control of `012-main-window-controls`, the permission dialog of `013-dialogs` and the language server warning of `007-settings`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/SettingsPermissions.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 3. The mode, the six actions and the trusted folder switches change sample state as the design's `this.state` does (`mode`, `acts`, `trust`), and the preview follows; the sample rules from `crates/coris_ui/src/sample.rs` render, and adding or removing a rule changes the sample list. Nothing is written and no agent is affected.
- **Part B, real data**: User Story 4. Reading and writing the layers needs `coris_settings` (M1 in `docs/ARCHITECTURE.md`); applying the mode, actions and rules to tool calls needs the permission decisions of `coris_agent` (M6); trusted folders gate language servers in `coris_lsp` (M2) and agent tools in `coris_agent` (M6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Set what agents may do without asking (Priority: P1)

A developer chooses how much a new session may do on its own, and sets each kind of action to Allow, Ask or Deny.

**Why this priority**: Agents act only through permission decisions (constitution III); this page is where the user makes the standing ones.

**Independent Test**: With the sample data, change the mode and each action; the hint and the preview follow as in `SettingsPermissions.dc.html`.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects Permissions in the navigation, **Then** the content area shows the scope row (User, Workspace, one chip per folder, with the hint "A folder's setting overrides the workspace, which overrides the user."), the heading "Permissions" with "What agents may do without asking. Anything set to Ask shows a permission request in the session; Deny is refused without asking.", a left column and a right column 340 wide, 24 apart.
2. **Given** "Default mode for new sessions" (`foreground-bright`, weight 500), **When** the user picks Ask, Accept edits or Auto in its segmented control, **Then** the hint below reads "Every edit and every command asks first.", "File edits in the workspace go through; commands still ask." or "The agent decides. Deny rules and untrusted folders still apply."
3. **Given** ACTIONS, **When** it renders, **Then** a card on `panel` with a `border-strong` outline and a radius of 8 has six rows 42 high, divided by `border` lines: "Read files in the workspace", "Edit files in the workspace", "Run terminal commands" ("unless a rule matches"), "Use the network" ("fetch, install, clone"), "Read or write outside the workspace" and "Push to a remote", each with the hint after the name in `muted` at 12 and an Allow / Ask / Deny segmented control.
4. **Given** an action's control, **When** the user picks a value, **Then** the chosen option has the `selected` background and its text is `success` for Allow, `foreground-bright` for Ask and `danger` for Deny; the other options are `muted`.
5. **Given** SAVED AS, **When** any value changes, **Then** the code block on `sunken` (padding 10 by 12, radius 6, code font at 12, line height 19) shows the selected scope's file as a comment and the `[permissions]` table as it will be written: `mode = "ask" | "accept_edits" | "auto"` and `read`, `edit`, `run_command`, `network`, `outside_workspace`, `git_push`, each `"allow" | "ask" | "deny"`.
6. **Given** the status bar, **When** Permissions is active, **Then** it reads "Settings" on the left and "Saved to <file>" on the right for the selected scope.
7. **Given** the mode and the actions both apply to a tool call, **When** they disagree (for example mode Ask with "Edit files" set to Allow), **Then** [NEEDS CLARIFICATION: how do the mode and the six actions combine? Is the mode only a preset that fills in the actions, does it override them for the session, or do the actions override the mode?]

---

### User Story 2 - Command rules (Priority: P1)

The developer allows or denies specific commands, so common safe commands run without asking and dangerous ones are always refused.

**Why this priority**: "Always allow" on a permission request (`012-main-window-controls`) adds its rule here; the user needs to see and remove it.

**Independent Test**: With the sample data, add an Allow and a Deny rule and remove one; the list follows.

**Acceptance Scenarios**:

1. **Given** COMMAND RULES, **When** it renders, **Then** a card has one row 34 high per rule, divided by `border` lines: the kind 42 wide at 12, weight 500 ("Deny" in `danger`, "Allow" in `success`), the pattern in the code font in `foreground-bright` cut with an ellipsis, the scope in `muted` at 12 ("User" or a folder) and a "×" button in `muted` labelled "Remove rule".
2. **Given** the last row of the card (36 high), **When** it renders, **Then** it has a field 24 high in the code font on `sunken` with a `border` outline and a radius of 5, showing an example pattern in `subtle` while empty, followed by "+ Allow" and "+ Deny" chips.
3. **Given** a pattern typed in the field, **When** the user presses "+ Allow" or "+ Deny", **Then** a rule of that kind is added for the selected scope and the field empties; **When** the user presses "×" on a rule, **Then** it is removed.
4. **Given** the card, **When** it renders, **Then** the note below it reads "Checked before "Run terminal commands". The first matching rule wins, Deny before Allow. "Always allow" on a permission request adds a rule here."
5. **Given** a command, **When** rules are checked, **Then** Deny rules are checked before Allow rules, the first rule whose pattern matches decides, and `*` in a pattern matches any text; when no rule matches, "Run terminal commands" decides.
6. **Given** an Allow rule such as `cargo test *`, **When** the agent asks to run a command line that holds more than one command (for example joined with `&&`, `;` or a pipe), **Then** [NEEDS CLARIFICATION: does an Allow rule match only when every command in the line matches an Allow rule, or does such a line always fall back to "Run terminal commands"? Matching the line as one string would let `cargo test && rm -rf ~` through.]

---

### User Story 3 - Trusted folders (Priority: P1)

The developer marks which folders of the workspace may run code, and sees what a restricted folder means.

**Why this priority**: Repository code is untrusted until the user says otherwise (constitution III); this is where the user says so.

**Independent Test**: With the sample data, switch each folder; the label and its description follow.

**Acceptance Scenarios**:

1. **Given** TRUSTED FOLDERS, **When** it renders, **Then** a card has one row 38 high per folder: the folder's name 60 wide, weight 500, `foreground-bright`, a description in `muted` at 12, "Trusted" or "Restricted" 62 wide, right aligned, in `muted` at 12, and a switch (34×20, `success` on, `border-strong` off).
2. **Given** a trusted folder, **When** its row renders, **Then** the description reads "Language servers and tasks may run code from this folder"; for a restricted folder it reads "Opened read-only for tools; nothing from it is executed".
3. **Given** a folder, **When** the user flips its switch, **Then** it changes between Trusted and Restricted.

---

### User Story 4 - The permissions decide real tool calls (Priority: P2)

Part B. The saved mode, actions, rules and trust decide what each agent session may do, and what still needs the user.

**Why this priority**: Makes the page real; depends on agents (M6).

**Independent Test**: Add a Deny rule `rm -rf *`; an agent that asks to run `rm -rf build` is refused without a card. Set "Run terminal commands" to Ask; a command that no rule matches shows the permission card. Press "Always allow" on a card; a new Allow rule appears here.

**Acceptance Scenarios**:

1. **Given** a tool call from a session, **When** a Deny rule or a Deny action matches it, **Then** it is refused without asking and the session is told.
2. **Given** a tool call set to Ask (and not decided by a rule), **When** it arrives, **Then** the permission card shows in the session (`012-main-window-controls`), or the dialog of `013-dialogs` when that session is not on screen.
3. **Given** a tool call set to Allow or matched by an Allow rule, **When** it arrives, **Then** it runs without asking.
4. **Given** "Always allow" pressed on a permission request, **When** it is saved, **Then** an Allow rule for the command's prefix, scoped to the session's folder, appears in COMMAND RULES (`012-main-window-controls`, User Story 1).
5. **Given** a new session, **When** it starts, **Then** its mode is the default mode resolved for its folder.
6. **Given** a restricted folder, **When** an agent asks to edit a file in it or to run a command there, **Then** it is refused, in any mode ("untrusted folders still apply"); and its language servers do not start without the warning dialog of `007-settings`.
7. **Given** a change on this page, **When** it is saved, **Then** it applies to the next decision of every running session, without restarting them.
8. **Given** a workspace or folder layer, **When** it sets a mode, an action or an Allow rule that gives the agent more than the user layer does, **Then** [NEEDS CLARIFICATION: may a workspace or folder layer loosen permissions at all? A folder's `.coris/settings.toml` may come with the repository, which is untrusted (constitution III); one choice is that these layers may only tighten (Ask or Deny) unless the folder is trusted.]

### Edge Cases

- A rule with an empty pattern: "+ Allow" and "+ Deny" do nothing.
- The same pattern added twice to the same scope: it is kept once.
- A pattern that is only `*`: as an Allow rule it would allow every command; it is added only as written by the user, and the row shows it like any other.
- A folder removed from the workspace: its rules and its trust are kept in the user's data and apply again if it is added back; its trust row disappears.
- A tool call that touches files in two folders, one trusted and one restricted: the restricted folder's limits apply.
- A settings file with a syntax error: the page shows the error and does not overwrite the file (as `007-settings`).

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: Permissions MUST open from the Settings navigation and show the mode, ACTIONS, TRUSTED FOLDERS, COMMAND RULES and SAVED AS as in `SettingsPermissions.dc.html`.
- **FR-002**: The mode and each action MUST allow one value at a time, with the hint and colors of User Story 1.
- **FR-003**: Rules MUST be addable as Allow or Deny and removable; the preview MUST follow every change of mode and action.
- **FR-004**: The trust switches MUST toggle and update their label and description.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_settings`, M1; `coris_lsp`, M2; `coris_agent`, M6)

- **FR-006**: Every tool call MUST be decided by, in order: Deny rules and actions set to Deny, restricted folder limits, Allow rules (for commands), then the mode and the action's setting; a tool call no setting allows MUST ask the user. Coris MUST NOT allow a call the user has not allowed (constitution III).
- **FR-007**: Deny MUST always win over Allow, and a restricted folder MUST limit every mode, including Auto.
- **FR-008**: The mode and actions MUST be saved in the `[permissions]` table of the selected scope's layer, exactly as the preview shows.
- **FR-009**: A folder MUST NOT be able to mark itself trusted: trust MUST NOT be read from a file inside the folder (constitution III).
- **FR-010**: Permission decisions MUST be made in `coris_agent`, behind its own types, not in the interface (constitutions I and V).
- **FR-011**: No credential MUST be shown, asked for or stored on this page (constitution IV).

### Key Entities

- **Permission mode**: Ask, Accept edits or Auto; the default for new sessions, per scope.
- **Action setting**: one of six actions (read, edit, run command, network, outside workspace, git push), each Allow, Ask or Deny, per scope.
- **Command rule**: kind (Allow or Deny), pattern, scope (User or a folder).
- **Folder trust**: Trusted or Restricted, per folder, held outside the folder.

## Out of scope

The permission card and the mode control in the composer (`012-main-window-controls`); the permission dialog (`013-dialogs`); permissions for tools other than the six actions and commands; editing rules in place (a rule is removed and added again); the other Settings pages.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 action rows are 42 high, trust rows 38, rule rows 34 and the add row 36, and the right column is 340 wide, matching `SettingsPermissions.dc.html` within 1 px.
- **SC-003**: Window tests show the mode hint, the action colors and the preview following each change with the sample data.
- **SC-004** (Part B): Unit tests in `coris_agent` cover every order of FR-006: a Deny rule over an Allow action, an Allow rule over an Ask action, a restricted folder under Auto, and a call that nothing allows asking the user.
- **SC-005** (Part B): A change on this page applies to the next tool call of a running session.

## Assumptions

- The design's initial values are the defaults for a new user: mode Ask; read Allow; edit, run commands, network and push Ask; outside the workspace Deny. Because a default of Allow for reading is an allowance the user did not make, `/speckit-plan` checks it against constitution III.
- Choosing Auto is the user's explicit allowance in the sense of constitution III; Coris never chooses it on the user's behalf.
- A new rule takes the scope selected in the scope row; the design shows rules with the scopes User and a folder.
- The trust description follows the switch; the design shows each folder in its initial state.
- "Opened read-only for tools" means agent tools may read in a restricted folder but not edit or run commands there.
- The folder names, rules and the workspace file name in the design are sample data.
