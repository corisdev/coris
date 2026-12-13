# Research: Settings, Permissions page

Decisions for `plan.md`. The spec's three clarifications (2026-12-13) are taken as given; this file decides what they and the spec leave open.

## R1. Where Coris decides: in the driver, before the card

**Decision**: When an agent sends `session/request_permission`, the driver of `coris_agent` (`driver.rs`, `fn permission`) evaluates the session's `Policy` first:

- **Allow**: answer at once with the agent's `AllowOnce` option; the request is recorded already decided, with the reason.
- **Deny**: answer at once with `RejectOnce` (else `RejectAlways`, else Cancelled); recorded as decided, with the reason.
- **Ask**: as today: a pending card, the session goes to NeedsApproval.

**Rationale**: Deciding before the entry is pushed means no card flashes, no NeedsApproval state and no "needs approval" notification for calls the settings decide (`notice_for`). The decision stays in the core crate (FR-010) and is tested without a window.

**Alternatives considered**:
- Decide in `coris_ui` when the Permission event arrives, then call `decide`: the pending state and its notification would already have fired.
- Pick `AllowAlways` when allowing: it would teach the agent a standing rule the user never saw. Coris keeps standing rules on this page only.

## R2. How the driver gets the policy, and keeps it current

**Decision**: A new command `AgentProcess::set_policy(session, Policy)`. `coris_ui` sends it:

- right after `open`/`open_after`;
- after every settings change it applies (`apply_settings_change`, including writes from this page);
- after every trust change (this page's switches, the git panel's "Trust and continue", the worktree trust dialog).

The driver keeps one `Policy` per session. A session with no policy yet uses `Policy::default()`, which asks for everything.

**Rationale**:
- US4.7: a change applies to the next decision without a restart.
- The driver stays a plain value holder, with no settings or SQLite access, so `coris_agent` gains no dependency.

**Alternatives considered**:
- A shared `Arc<RwLock<…>>` read by the driver: it hides when values change and adds locking for no gain.
- `coris_agent` reading settings itself: it would make `coris_agent` depend on `coris_settings` and `coris_workspace`.

## R3. Where the permission types and the layer merge live

**Decision**: Everything about permissions is in a new module `coris_agent::permissions`:

- the serde types of the `permissions` object of one layer (`PermissionLayer`);
- the merge of the layers with FR-014's tighten-only rule (`Policy::combine`);
- the command splitter (R6);
- the decision (`Policy::decide`);
- the "Allow always" rule maker (R9).

`coris_settings` gains one generic read, `SettingsStore::layer_value(scope, key) -> Option<&Value>`: the raw value at a dotted key in one layer. `coris_ui` collects the layer values, parses them with `PermissionLayer` and calls `Policy::combine`.

The ordinary merge of `Settings` cannot be used, for two reasons:
- it replaces arrays, while rules from several layers must add up;
- it lets the more specific layer win, while FR-014 lets it only tighten.

`Settings` does not type `permissions`, so it ignores the key, as it ignores any unknown key.

**Rationale**:
- FR-010 puts decisions in `coris_agent`.
- Keeping the schema next to the decision avoids two copies of `Mode` and `Level`.
- No new crate dependency.

**Alternatives considered**:
- `PermissionSettings` in `coris_settings`, with `coris_agent` depending on it: this adds a core-to-core dependency for six enums.
- A new `coris_permissions` crate: there is only one user (constitution VI).

## R4. Merging layers: tighten only, except a trusted folder

**Decision**: `Policy::combine(layers, folder_trusted)` takes the layers in order: user, workspace, folder.

- **Mode and actions** start from the defaults (R5). Each value of each layer is then applied:
  - the user layer and a trusted folder's layer replace the value;
  - the workspace layer and an untrusted folder's layer may only make it stricter.
  - Strictness: Deny > Ask > Allow for actions; Ask > Accept edits > Auto for the mode.
- **Rules**:
  - Deny rules of every layer apply.
  - Allow rules apply from the user layer, from the user layer's rules pinned to this folder (R9), and from a trusted folder's layer.
  - Allow rules in the workspace layer or in an untrusted folder's layer are ignored.
- **Invalid values**: a value that does not parse counts as Ask for an action or the mode (never looser than asking). A rule entry that does not parse is skipped. Both are reported in the page's error banner (the settings error line of `007`).

On the page, the same rule decides which choices are disabled (FR-014): at the Workspace scope, and at a restricted folder's scope, an option looser than what the scope inherits is disabled, with the tooltip "Only the user settings or a trusted folder can allow more". "+ Allow" is disabled there with the same tooltip.

**Rationale**: The workspace file and a folder's `.coris/settings.json` can arrive with a repository or a shared workspace (constitution III). A trusted folder is the user's own statement that its files are theirs.

**Alternatives considered**:
- Letting the workspace layer loosen: a shared `.coris-workspace` is as untrusted as a repository file.

## R5. Defaults and the "Read files" allowance

**Decision**: The design's initial values become `Policy` defaults:

| Setting | Default |
|---|---|
| mode | Ask |
| read | Allow |
| edit, run_command, network, git_push | Ask |
| outside_workspace | Deny |

**Rationale (constitution III)**:
- A read executes nothing.
- `027` already answers `fs/read_text_file` inside the session's folder without asking (its path rule).
- Asking for every read would make every session unusable without changing what the agent can already read through ACP.

A read outside the workspace still meets "outside_workspace", which is Deny. Auto stays the user's choice and is never set for them.

**Alternatives considered**:
- Read defaulting to Ask: safe on paper, but noisy, and inconsistent with the file reads already served.

## R6. Classifying a request into actions

**Decision**: `PermissionKind` gains `Read` and `Fetch`. The ACP mapping in `acp.rs` becomes:

| ACP tool kind | `PermissionKind` |
|---|---|
| `Read`, `Search` | `Read` |
| `Fetch` | `Fetch` |
| `Execute` | `Command` |
| `Edit`, `Delete`, `Move`, or any request with a diff | `Edit` |
| anything else | `Other` |

`Policy::decide(&Call)` takes a `Call { kind, command, paths }`. The paths are the tool call's locations and diff paths; relative paths are joined to the session's workdir and normalized lexically, without touching the disk. The request is then mapped to actions:

| Request | Action |
|---|---|
| `Read` | read |
| `Edit` | edit |
| `Fetch` | network |
| `Command` | run_command, after the rules (R7) |
| a command segment whose words start with `git push` | git_push as well |

Then:
- Any path outside every workspace root (the workspace folders and the session's workdir) adds outside_workspace.
- When several actions apply, the strictest one decides.
- `Other` (think, mode switch, MCP tools…) always asks: the spec leaves other tools out of scope, so Coris neither allows nor refuses them on its own.

"Use the network" therefore covers fetch tool calls. A command that reaches the network (`curl`, `npm install`) is a command and follows "Run terminal commands" and the rules; Coris cannot tell reliably which commands reach the network.

**Alternatives considered**:
- Guessing network use from command names: unreliable, and it would give the user a false sense of control.

## R7. Command lines and rule matching (FR-013, US2.5–6)

**Decision**: The splitter in `coris_agent::permissions` reads a line as a small subset of POSIX shell:

- single and double quotes and backslash escapes are respected;
- outside quotes, `&&`, `||`, `;`, `|`, `&` and newlines separate commands.

Command substitution (`$(`, `` ` ``, `<(`, `>(`) and subshells (`(` at the start of a command) mark the line **opaque**:

- an opaque line never matches an Allow rule;
- for the Deny check, the text inside them is split too, so `echo $(rm -rf x)` still meets a `rm -rf *` Deny rule.

Matching:

- Each command is trimmed and its runs of whitespace are collapsed.
- A pattern matches the whole command; `*` matches any text, including none.
- A pattern ending in ` *` also matches the command without the trailing space, so `cargo test *` matches `cargo test`.
- Deny rules are checked first: any command matching a Deny rule denies the line.
- Then, when the line is not opaque and every command matches an Allow rule, the line is allowed.
- Otherwise "Run terminal commands" decides, and git_push for segments starting with `git push`.

"First matching rule wins" (the page's note) means only Deny before Allow: inside one kind, order does not change the outcome.

**Rationale**: It covers the spec's example (`cargo test && rm -rf ~` is not allowed by `cargo test *`) without a shell parser dependency (constitution VI). When in doubt the result is "not allowed by rules", which falls back to asking, never to allowing.

**Alternatives considered**:
- A shell-parsing crate: a new dependency for a check whose safe failure is "ask".

## R8. Restricted folders

**Decision**: A session's folder is restricted when `StateStore::is_trusted(folder)` is false. Its worktree sessions use the trust of their project folder.

In a restricted folder, Edit and Command requests are denied in every mode, with the reason "<folder> is restricted. Trust it in Settings › Permissions". This is the design's "Opened read-only for tools; nothing from it is executed" (US4.6, FR-007). Reads follow their action. A path in a restricted workspace folder makes an edit in it denied even when the session's own folder is trusted (edge case "two folders").

The trust switch writes through `StateStore::set_trusted`, the same store and call as the git panel's trust dialog, so both follow one value (US3.3). Language servers keep their own warning of `007`; this page adds no LSP behavior.

**Consequence to know before building**: Folders start untrusted. Until the user trusts a folder (here, or through the git panel or worktree dialogs), every edit and command an agent asks for in it is refused. The refusal card carries the reason and where to change it. This follows the spec as written.

## R9. "Allow always" and where rules are written

**Decision**:

- **Rules added on the page** go to the selected scope's layer, under `permissions.rules`, as `{ "kind": "allow" | "deny", "pattern": "…" }` (FR-003, FR-008). The SAVED AS preview shows them.
- **"Allow always"** on a command's permission card does two things:
  - it answers the agent with that option;
  - it appends, in the **user** layer, one rule per command of the line: `{ "kind": "allow", "pattern": "<prefix> *", "folder": "<absolute folder path>" }`. The prefix is the first word, plus the second word when it does not start with `-` and does not contain `/` (`cargo test --release` → `cargo test *`). An opaque line adds no rule.

A rule's scope shown on the page:
- "User" for a user-layer rule without `folder`;
- the folder's name for a user rule pinned to that folder, or for a rule in that folder's layer;
- "Workspace" for a rule in the workspace layer.

**Rationale**:
- Writing "Allow always" into the folder's own `.coris/settings.json` would edit the repository on a click.
- It would also be ignored for an untrusted folder (R4).
- The user layer is the user's own data, which matches the edge case "its rules … are kept in the user's data".

The spec's assumption about rule scopes is corrected to say this.

## R10. The mode for sessions

**Decision**: The mode in a session's `Policy` is the mode resolved for its folder, re-sent with every policy update.

**Rationale**:
- There is no per-session Coris mode control yet. The composer's mode menu switches the agent's own modes (`027`), and Coris's own control belongs to `012`.
- A new session therefore starts with the folder's default (US4.5), and a running session follows a changed default.
- When `012` adds a per-session override, `set_policy` already carries the mode it would replace.

## R11. Showing decisions in the conversation

**Decision**: `PermissionRequest` gains `reason: Option<String>` (serde default, so saved sessions still load). It is set only when the policy decided. Its text names what decided:

- "Allowed by rule `cargo test *`";
- "Refused by rule `rm -rf *`";
- "Refused: Push to a remote is set to Deny";
- "Allowed: mode Auto";
- the restricted-folder text of R8.

The chat draws such a request as one compact line (the decided card of `027` with the reason in place of the buttons). It never goes through NeedsApproval.

**Rationale**: The user sees what ran or was refused without asking, and why.

## R12. Page structure and reuse

**Decision**: New module `coris_ui/src/permissions_view.rs`. It reuses General's scope row, `RowSpec` marks (dot, "From …", Reset), `column`, `field` and switch styles, which are already `pub(crate)` since `026`.

- A segmented control helper, local to the module, draws the mode and the six actions. It is the module's only new widget; there is no second user yet to move it to `widgets.rs`.
- Writes go through `SettingsStore::write` / `remove` at the selected scope, as General's do.
- The rules list reads `layer_value(scope, "permissions.rules")`, appends or removes, and writes the whole array back.
- Trust switches call `StateStore::set_trusted`, then re-send every session's policy.

**Rationale**: Same layering UX as General and Git (US1.5) at little cost.

## R13. Tests

**Decision**:

- **`coris_agent::permissions` unit tests** cover SC-004: every step of FR-006's order, each mode of FR-012, the compound and opaque lines of FR-013, FR-014's tighten-only merge (workspace and untrusted folder cannot loosen, a trusted folder can), invalid values counting as Ask, and the "Allow always" prefix.
- **A driver test with the fake agent** (`testing.rs`) checks that an allowed request is answered without a pending entry, a denied one with the reject option, and that `set_policy` changes the next decision (SC-005).
- **`coris_settings`**: `layer_value` per scope.
- **`coris_ui` window tests**:
  - the hint, the action colors, the preview and the file following a change (SC-003);
  - a rule added, deduplicated and removed;
  - a trust switch updating its row and the git panel's trust;
  - disabled looser choices with their tooltip at Workspace scope;
  - "Allow always" adding a pinned user rule.
