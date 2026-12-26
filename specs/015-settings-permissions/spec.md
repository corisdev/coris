# Feature Specification: Settings, Permissions page

**Feature Branch**: `feat/015-settings-permissions`

**Created**: 2026-12-11

**Status**: Implemented

**Input**: The Permissions page of Settings: the default permission mode for new sessions (Ask, Accept edits, Auto), six agent actions each set to Allow / Ask / Deny, command rules with a scope, trusted folders, and a preview of what is saved. Depends on `007-settings` (the Settings tab, navigation and scope chips); feeds the permission card and mode control of `012-main-window-controls`, the permission dialog of `013-dialogs` and the language server warning of `007-settings`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (the page is unchanged since `c6021cd`; the navigation now lists General, Agents, Permissions, Git, Appearance, Keymap); `b0b3d17` adds only the menu labels of the title bar Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/SettingsPermissions.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## One pass on real data

What Part B waited for now exists: the settings layers with scopes, dot, origin and Reset (`007`, `014`), trusted folders in the user's state database (`004`), and agent sessions whose permission requests reach Coris (`027`). The page is therefore built on the real settings and trust from the start, as `014` and `026` were; no sample permission state is added. User Stories 1 to 3 are the page; User Story 4 makes its values decide real tool calls.

## Clarifications

### Session 2026-12-13

- Q: How do the mode and the six actions combine? → A: The action is the base; Ask makes edits and commands ask, Accept edits makes edits Allow unless Deny, Auto makes everything not Deny Allow; Deny and restricted folders always win.
- Q: How does an Allow rule match a line with several commands? → A: Allowed only if every command matches an Allow rule; substitution and subshells never match Allow; any Deny match denies the line.
- Q: May workspace or folder layers loosen permissions? → A: Only tighten, except a trusted folder's layer; looser choices are disabled with a tooltip at those scopes.

### Session 2026-12-26

- Q: Does "nothing from it is executed" hold for the agent itself? → A: It did not. *Tried*: opening a session, with no message sent, ran a `SessionStart` hook and an `.mcp.json` server with Claude Code (adapter 0.119.2), and a server of `.codex/config.toml` with Codex (adapter 2.14.1, which trusts every folder that Codex has no word on). With `settingSources: ["user"]` and `trust_level = "untrusted"` neither ran. FR-017 and FR-018 are added.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Set what agents may do without asking (Priority: P1)

A developer chooses how much a new session may do on its own, and sets each kind of action to Allow, Ask or Deny.

**Why this priority**: Agents act only through permission decisions (constitution III); this page is where the user makes the standing ones.

**Independent Test**: Change the mode and each action at a scope; the hint, the preview and that scope's settings file follow.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects Permissions in the navigation, **Then** the content area shows the scope row (User, Workspace, one chip per folder, shared with General and Git, with the hint "A folder's setting overrides the workspace, which overrides the user."), the heading "Permissions" with "What agents may do without asking. Anything set to Ask shows a permission request in the session; Deny is refused without asking.", a left column and a right column 340 wide, 24 apart.
2. **Given** "Default mode for new sessions" (`foreground-bright`, weight 500), **When** the user picks Ask, Accept edits or Auto in its segmented control, **Then** the hint below reads "Every edit and every command asks first.", "File edits in the workspace go through; commands still ask." or "The agent decides. Deny rules and untrusted folders still apply."
3. **Given** ACTIONS, **When** it renders, **Then** a card on `panel` with a `border-strong` outline and a radius of 8 has six rows 42 high, divided by `border` lines: "Read files in the workspace", "Edit files in the workspace", "Run terminal commands" ("unless a rule matches"), "Use the network" ("fetch, install, clone"), "Read or write outside the workspace" and "Push to a remote", each with the hint after the name in `muted` at 12 and an Allow / Ask / Deny segmented control.
4. **Given** an action's control, **When** the user picks a value, **Then** the chosen option has the `selected` background and its text is `success` for Allow, `foreground-bright` for Ask and `danger` for Deny; the other options are `muted`.
5. **Given** SAVED AS, **When** any value changes, **Then** the code block on `sunken` (padding 10 by 12, radius 6, code font at 12, line height 19) shows the selected scope's file as a comment and the `permissions` object as it will be written to that settings file: `"mode": "ask" | "accept_edits" | "auto"` and `read`, `edit`, `run_command`, `network`, `outside_workspace`, `git_push`, each `"allow" | "ask" | "deny"`. A value set at the selected scope carries the dot, "From User" / "From Workspace" and Reset of General.
6. **Given** the status bar, **When** Permissions is active, **Then** it reads "Settings" on the left and "Saved to <file>" on the right for the selected scope.
7. **Given** the mode and the actions both apply to a tool call, **When** they disagree (for example mode Ask with "Edit files" set to Allow), **Then** the action's value is the base and the mode loosens or tightens it: Ask makes every edit and command ask even when its action is Allow (Read follows its action); Accept edits makes "Edit files" Allow unless it is Deny; Auto makes every action that is not Deny Allow. A Deny action, a Deny rule and a restricted folder always win over the mode.

---

### User Story 2 - Command rules (Priority: P1)

The developer allows or denies specific commands, so common safe commands run without asking and dangerous ones are always refused.

**Why this priority**: "Always allow" on a permission request (`012-main-window-controls`) adds its rule here; the user needs to see and remove it.

**Independent Test**: Add an Allow and a Deny rule at a scope and remove one; the list and that scope's settings file follow.

**Acceptance Scenarios**:

1. **Given** COMMAND RULES, **When** it renders, **Then** a card has one row 34 high per rule, divided by `border` lines: the kind 42 wide at 12, weight 500 ("Deny" in `danger`, "Allow" in `success`), the pattern in the code font in `foreground-bright` cut with an ellipsis, the scope in `muted` at 12 ("User" or a folder) and a "×" button in `muted` labelled "Remove rule".
2. **Given** the last row of the card (36 high), **When** it renders, **Then** it has a field 24 high in the code font on `sunken` with a `border` outline and a radius of 5, showing an example pattern in `subtle` while empty, followed by "+ Allow" and "+ Deny" chips.
3. **Given** a pattern typed in the field, **When** the user presses "+ Allow" or "+ Deny", **Then** a rule of that kind is added for the selected scope and the field empties; **When** the user presses "×" on a rule, **Then** it is removed.
4. **Given** the card, **When** it renders, **Then** the note below it reads "Checked before "Run terminal commands". The first matching rule wins, Deny before Allow. "Always allow" on a permission request adds a rule here."
5. **Given** a command, **When** rules are checked, **Then** Deny rules are checked before Allow rules, the first rule whose pattern matches decides, and `*` in a pattern matches any text; when no rule matches, "Run terminal commands" decides.
6. **Given** an Allow rule such as `cargo test *`, **When** the agent asks to run a command line that holds more than one command (for example joined with `&&`, `;` or a pipe), **Then** the line is allowed by rules only when every command in it matches an Allow rule; a line holding command substitution (`$(…)`, backticks) or a subshell never matches an Allow rule and falls back to "Run terminal commands"; if any command in the line matches a Deny rule, the whole line is denied. `cargo test && rm -rf ~` therefore does not run on the `cargo test *` rule.

---

### User Story 3 - Trusted folders (Priority: P1)

The developer marks which folders of the workspace may run code, and sees what a restricted folder means.

**Why this priority**: Repository code is untrusted until the user says otherwise (constitution III); this is where the user says so.

**Independent Test**: Switch a folder to Trusted and back; the label, the description and the user's trusted-folder list follow, and nothing is written inside the folder.

**Acceptance Scenarios**:

1. **Given** TRUSTED FOLDERS, **When** it renders, **Then** a card has one row 38 high per folder: the folder's name 60 wide, weight 500, `foreground-bright`, a description in `muted` at 12, "Trusted" or "Restricted" 62 wide, right aligned, in `muted` at 12, and a switch (34×20, `success` on, `border-strong` off).
2. **Given** a trusted folder, **When** its row renders, **Then** the description reads "Its code may run"; for a restricted folder it reads "Nothing from it runs". After it stands what the folder brings for agents, as a link (`091`).
3. **Given** a folder, **When** the user flips its switch, **Then** it changes between Trusted and Restricted, and the git panel's trust (the dialog before a first write, `004`) follows the same value.
4. **Given** a switch to Trusted, **When** it is pressed, **Then** the trust is saved for that folder at once; trusting a folder is the user's explicit decision and is never made on the user's behalf. The switch does not allow what the folder brings for agents: the first agent asks (`091` FR-006).

---

### User Story 4 - The permissions decide real tool calls (Priority: P2)

The saved mode, actions, rules and trust decide what each agent session may do, and what still needs the user.

**Why this priority**: Without it the page stores choices nothing reads; it changes how every permission request of `027` is answered.

**Independent Test**: Add a Deny rule `rm -rf *`; an agent that asks to run `rm -rf build` is refused without a card. Set "Run terminal commands" to Ask; a command that no rule matches shows the permission card. Press "Always allow" on a card; a new Allow rule appears here.

**Acceptance Scenarios**:

1. **Given** a tool call from a session, **When** a Deny rule or a Deny action matches it, **Then** it is refused without asking and the session is told.
2. **Given** a tool call set to Ask (and not decided by a rule), **When** it arrives, **Then** the permission card shows in the session (`012-main-window-controls`), or the dialog of `013-dialogs` when that session is not on screen.
3. **Given** a tool call set to Allow or matched by an Allow rule, **When** it arrives, **Then** it runs without asking.
4. **Given** "Allow always" pressed on a command's permission request, **When** it is saved, **Then** an Allow rule for the command's prefix, scoped to the session's folder, appears in COMMAND RULES.
5. **Given** a new session, **When** it starts, **Then** its mode is the default mode resolved for its folder.
6. **Given** a restricted folder, **When** an agent asks to edit a file in it or to run a command there, **Then** it is refused, in any mode ("untrusted folders still apply"); and its language servers do not start without the warning dialog of `007-settings`.
7. **Given** a change on this page, **When** it is saved, **Then** it applies to the next decision of every running session, without restarting them.
8. **Given** a workspace or folder layer, **When** it sets a mode, an action or an Allow rule that gives the agent more than the user layer does, **Then** the looser value is ignored and the user layer's value applies: workspace and folder layers may only tighten (Ask or Deny), except the layer of a trusted folder, which may loosen. On the page, at a scope that may not loosen, the looser choices are disabled with a tooltip saying why.

### Edge Cases

- A rule with an empty pattern: "+ Allow" and "+ Deny" do nothing.
- The same pattern added twice to the same scope: it is kept once.
- A pattern that is only `*`: as an Allow rule it would allow every command; it is added only as written by the user, and the row shows it like any other.
- A folder removed from the workspace: its rules and its trust are kept in the user's data and apply again if it is added back; its trust row disappears.
- A tool call that touches files in two folders, one trusted and one restricted: the restricted folder's limits apply.
- A settings file with a syntax error: the page shows the error and does not overwrite the file (as `007-settings`).

## Requirements *(mandatory)*

### Functional Requirements

**The page**

- **FR-001**: Permissions MUST open from the Settings navigation and show the mode, ACTIONS, TRUSTED FOLDERS, COMMAND RULES and SAVED AS as in `SettingsPermissions.dc.html`.
- **FR-002**: The mode and each action MUST allow one value at a time, with the hint and colors of User Story 1.
- **FR-003**: Rules MUST be addable as Allow or Deny and removable; each change MUST be written to the selected scope's settings file at once, and the preview MUST follow every change of mode and action.
- **FR-004**: The trust switches MUST toggle, update their label and description, and save the folder's trust in the user's own data.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`.

**Decisions on tool calls**

- **FR-006**: Every tool call MUST be decided by, in order: Deny rules and actions set to Deny, restricted folder limits, Allow rules (for commands), then the mode and the action's setting; a tool call no setting allows MUST ask the user. Coris MUST NOT allow a call the user has not allowed (constitution III). An agent's request to approve its plan is never allowed by a rule, an action or a mode; the user answers it (`069-plan-review` FR-002).
- **FR-007**: Deny MUST always win over Allow, and a restricted folder MUST limit every mode, including Auto.
- **FR-008**: The mode, actions and rules MUST be saved under the `permissions` key of the selected scope's settings layer, exactly as the preview shows.
- **FR-009**: A folder MUST NOT be able to mark itself trusted: trust MUST NOT be read from a file inside the folder (constitution III).
- **FR-010**: Permission decisions MUST be made in `coris_agent`, behind its own types, not in the interface (constitutions I and V).
- **FR-011**: No credential MUST be shown, asked for or stored on this page (constitution IV).
- **FR-012**: The mode MUST combine with the actions as in User Story 1, scenario 7: Ask makes edits and commands ask, Accept edits makes edits Allow unless Deny, Auto makes every action not set to Deny Allow.
- **FR-013**: A command line MUST be allowed by rules only when every command in it matches an Allow rule; command substitution and subshells MUST never match an Allow rule; a Deny match on any command MUST deny the line.
- **FR-014**: Workspace and folder layers MUST only tighten the mode, actions and rules, except the layer of a trusted folder; looser values from other layers MUST be ignored, and the page MUST disable them at those scopes with a tooltip. What a trusted folder's layer loosens counts only once the user has allowed it (`091`).

- **FR-015**: A folder the user added to a session (`085` User Story 4) MUST count as the workspace for that session's actions, not as outside of it; the settings of that folder MUST only tighten the session's.
- **FR-016**: Five actions about other sessions (`089`: list and read, send messages, rename, archive; `090`: split work into sessions) MUST stand in a section of their own, each at Ask by default. Sending messages, archiving and splitting work MUST NOT be allowed by any layer or mode; their row has no Allow, and `allow` in a file reads as Ask and is listed as a problem. Listing, reading and renaming follow Allow and mode Auto as the other actions do.
- **FR-017**: An agent that starts in a restricted folder MUST NOT read the settings the folder brings for it, as they run code before any request reaches Coris: Claude Code gets the user's settings only (no hooks, `.mcp.json`, skills or `CLAUDE.md` of the folder), Codex is told that the folder is not trusted, whatever its own settings say. An agent the user added under `agents` follows its own rules. Codex is told when it starts: while it still trusts a folder that is restricted now and works in another session, nothing opens in that folder and the message says why. The same holds for a trusted folder while the user has not allowed what it brings (`091` FR-008).
- **FR-018**: After a folder's trust changes, its sessions MUST be opened again with what holds now before their next message, a running turn ending first. An agent that cannot open a conversation again keeps the session as it is. So do they after a change of what the folder brings (`091` FR-010).

### Key Entities

- **Permission mode**: Ask, Accept edits or Auto; the default for new sessions, per scope.
- **Action setting**: one of six actions (read, edit, run command, network, outside workspace, git push) or of the five about other sessions (`089`, `090`), each Allow, Ask or Deny, per scope.
- **Command rule**: kind (Allow or Deny), pattern, scope (User or a folder).
- **Folder trust**: Trusted or Restricted, per folder, held outside the folder.

## Out of scope

The permission card and the mode control in the composer (`012-main-window-controls`); the permission dialog (`013-dialogs`); permissions for tools other than the six actions and commands; editing rules in place (a rule is removed and added again); the other Settings pages.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| SAVED AS | `[permissions]` TOML table in the workspace file | `"permissions": { … }` JSON in the scope's settings file; rules are not repeated there | Settings are JSON (`007`); rules are listed with their scope in COMMAND RULES |
| Command rules | Sample rules | Rules from the layers that apply at the scope; a rule written elsewhere shows "Set in <scope>" on its "×", an ignored Allow rule is drawn dim | FR-014 and rules are removed where they are written (research R9) |
| Actions and mode | Every option clickable | Options looser than the inherited value are disabled at the Workspace and a restricted folder's scope, with a tooltip | FR-014 |
| Errors | No error state | Parse errors and invalid `permissions` values are listed under the heading in `danger` | Edge case "a settings file with a syntax error"; research R4 |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 action rows are 42 high, trust rows 38, rule rows 34 and the add row 36, and the right column is 340 wide, matching `SettingsPermissions.dc.html` within 1 px.
- **SC-003**: Window tests show the mode hint, the action colors, the preview and the settings file following each change.
- **SC-004**: Unit tests in `coris_agent` cover every order of FR-006: a Deny rule over an Allow action, an Allow rule over an Ask action, a restricted folder under Auto, and a call that nothing allows asking the user. They also cover each mode of FR-012, compound lines of FR-013 (`cargo test && rm -rf ~` is not allowed by `cargo test *`) and an untrusted folder layer trying to loosen (FR-014).
- **SC-005**: A change on this page applies to the next tool call of a running session.

## Assumptions

- The design's initial values are the defaults for a new user: mode Ask; read Allow; edit, run commands, network and push Ask; outside the workspace Deny. Because a default of Allow for reading is an allowance the user did not make, `/speckit-plan` checks it against constitution III.
- Choosing Auto is the user's explicit allowance in the sense of constitution III; Coris never chooses it on the user's behalf.
- A new rule takes the scope selected in the scope row; the design shows rules with the scopes User and a folder.
- The trust description follows the switch; the design shows each folder in its initial state.
- "Opened read-only for tools" means agent tools may read in a restricted folder but not edit or run commands there.
- The folder names, rules and the workspace file name in the design are sample data.
- Coris's mode (Ask, Accept edits, Auto) is Coris's own decision on the permission requests an agent sends; it does not switch the agent's own modes (the composer's mode menu of `027`), and Coris never picks an agent mode that skips permission requests on the user's behalf.
- Settings are JSON (`007`): the design's `[permissions]` TOML table is the `permissions` object of the same layer file.
- A rule added on the page is written in the selected scope's layer and shows that scope. "Allow always" writes its rule in the user's own settings, pinned to the session's folder (shown with the folder's name), so a click never edits a file inside the repository and the rule is kept when the folder leaves the workspace.
