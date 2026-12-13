# UI contract: Settings › Permissions

Sizes and colors follow the spec's User Stories 1–3 (from `SettingsPermissions.dc.html`). Tokens come from `crates/coris_ui/src/theme.rs`; new `PERM_*` sizes are added there if no existing token matches. Element ids below are the ones window tests use.

## Layout

- `#settings-content` holds:
  - General's scope row (`scope-*` chips, shared scope);
  - the heading "Permissions" and its description;
  - two columns, 24 apart: the left one grows, the right one is 340 wide.
- **Left column**, top to bottom:
  - `perm-mode`: the label "Default mode for new sessions", a segmented control (`perm-mode-ask`, `perm-mode-accept_edits`, `perm-mode-auto`) and `perm-mode-hint`;
  - ACTIONS: `perm-actions` card with rows `perm-action-<key>`, 42 high;
  - TRUSTED FOLDERS (`perm-trust`).
- **Right column** (340): COMMAND RULES (`perm-rules` card, the add row, the note), then SAVED AS (`perm-saved-as`).

## Segmented controls

- Options: `perm-action-<key>-allow|ask|deny`, where `<key>` is `read`, `edit`, `run_command`, `network`, `outside_workspace`, `git_push`.
- The selected option has the `SELECTED` background. Its text is `SUCCESS` for Allow, `FOREGROUND_BRIGHT` for Ask, `DANGER` for Deny; the other options are `MUTED`.
- **Value shown**: the value resolved at the selected scope (R4).
- **Dot, "From User" / "From Workspace" and Reset**: General's row marks. The origin is the most specific layer at or below the scope that sets `permissions.<key>`; Reset removes the key from the selected scope's layer.
- **Disabled options** (FR-014): at the Workspace scope or a restricted folder's scope, an option looser than the value inherited from the layers below is drawn `SUBTLE`, does nothing on click and has the tooltip "Only the user settings or a trusted folder can allow more".
- **Mode hints**:

  | Mode | Hint |
  |---|---|
  | Ask | "Every edit and every command asks first." |
  | Accept edits | "File edits in the workspace go through; commands still ask." |
  | Auto | "The agent decides. Deny rules and untrusted folders still apply." |

## Command rules

- **Rows** `perm-rule-<n>`, 34 high:
  - kind label ("Deny" `DANGER`, "Allow" `SUCCESS`), 42 wide;
  - the pattern in the code font, cut with an ellipsis;
  - the scope ("User", "Workspace", or a folder name, R9);
  - `perm-rule-<n>-remove` "×", tooltip "Remove rule".
- **Which rules are listed**: those that apply at the selected scope:
  - the user rules (with the ones pinned to the selected folder);
  - the workspace rules;
  - the selected folder's own rules.
- **Inherited rules**: a rule from a layer other than the selected scope's is drawn the same way, but its "×" has the tooltip "Set in <scope>" and is disabled. Rules are removed where they are written.
- **Ignored rules**: an Allow rule that R4 ignores (workspace or untrusted folder layer) has its kind drawn `SUBTLE`, with the tooltip "Ignored: only the user settings or a trusted folder can allow more".
- **Add row**, 36 high:
  - `perm-rule-pattern` field, placeholder `npm run *`;
  - `perm-rule-add-allow` "+ Allow" and `perm-rule-add-deny` "+ Deny";
  - an empty or duplicate pattern does nothing;
  - "+ Allow" is disabled with the FR-014 tooltip where Allow rules would be ignored.
- **Note**: "Checked before "Run terminal commands". The first matching rule wins, Deny before Allow. "Always allow" on a permission request adds a rule here."

## Trusted folders

- One row `perm-trust-<n>` per workspace folder, 38 high:
  - the name;
  - the description: "Language servers and tasks may run code from this folder" when trusted, "Opened read-only for tools; nothing from it is executed" when restricted;
  - "Trusted" / "Restricted";
  - switch `perm-trust-<n>-switch`.
- The switch writes to the state database at once (US3.4). The git panel's sources follow (`GitPanel` refresh). Every running session's policy is re-sent (R2).
- Trust is the same at every scope, so the switches do not depend on the scope chip.

## Saved as

- `perm-saved-as` shows, on `SUNKEN` in the code font:
  - the first line: a comment with the selected scope's file, relative to its folder for a folder layer (as Git's SAVED AS), e.g. `// shop-platform.coris-workspace`;
  - then `"permissions": { … }` with `mode` and the six actions as resolved at the scope (JSON, two-space indent).
- Rules are not repeated in the preview: the list above shows them with their scope.
- **Status bar**: "Settings" on the left; on the right, "Saved to <file>" for the selected scope (General's line).

## Errors

- A layer whose file does not parse: the settings error banner of `007` shows, and nothing is written (edge case).
- Invalid `permissions` values: listed under the page heading in `DANGER`, as "permissions.<key>: …" (R4); the file's parse error is shown there too, as General does.

## Permission card (chat) changes

- A request with `reason` is drawn compact: the title line plus `reason`, with no buttons and no NeedsApproval state.
- "Allow always" on a Command card also appends the R9 rules to the user layer and refreshes the page.
- New kinds: `Read` → "<agent> wants to read a file"; `Fetch` → "<agent> wants to use the network". The other titles are unchanged.
