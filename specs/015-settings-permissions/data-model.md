# Data Model: Settings, Permissions page

## Settings key `permissions` (each layer)

In `~/.config/coris/settings.json`, the `settings` object of `.coris-workspace` and `<folder>/.coris/settings.json`:

```jsonc
"permissions": {
  "mode": "ask",                    // "ask" | "accept_edits" | "auto"
  "read": "allow",                  // each action: "allow" | "ask" | "deny"
  "edit": "ask",
  "run_command": "ask",
  "network": "ask",
  "outside_workspace": "deny",
  "git_push": "ask",
  "rules": [
    { "kind": "deny",  "pattern": "rm -rf *" },
    { "kind": "allow", "pattern": "cargo test *", "folder": "/Users/me/src/api" } // `folder` only in the user layer (R9)
  ]
}
```

Every field is optional; a missing field leaves the value of the layers before it (R4). `permissions.*` is not user-only: the workspace and folder layers may set it, under the tighten-only rule.

## `coris_agent::permissions`

| Type | Fields / variants | Notes |
|---|---|---|
| `Mode` | `Ask`, `AcceptEdits`, `Auto` | serde `snake_case`. Strictness: Ask > AcceptEdits > Auto. Default `Ask`. |
| `Level` | `Allow`, `Ask`, `Deny` | serde `snake_case`. Strictness: Deny > Ask > Allow. |
| `Action` | `Read`, `Edit`, `RunCommand`, `Network`, `OutsideWorkspace`, `GitPush` | `key()` gives the JSON key; `ALL` gives the page order. |
| `RuleKind` | `Allow`, `Deny` | |
| `Rule` | `kind: RuleKind`, `pattern: String`, `folder: Option<PathBuf>` | An empty pattern is never stored. |
| `PermissionLayer` | `mode: Option<Mode>`, `actions: [Option<Level>; 6]`, `rules: Vec<Rule>` | Parsed leniently, field by field: a value that does not read counts as Ask; a rule that does not read is skipped and reported (R4). |
| `LayerSource` | `User`, `Workspace`, `Folder { trusted: bool }` | Decides whether the layer may loosen. |
| `PermissionValues` | `mode: Mode`, `actions: [Level; 6]`, `allow: Vec<String>`, `deny: Vec<String>` | What applies at one place; `Default` is the R5 defaults; `combine(layers, folder)` merges (R4). |
| `Policy` | `values: PermissionValues`, `roots: Vec<(PathBuf, bool)>` (workspace root, trusted), `workdir: PathBuf`, `workdir_trusted: bool` | `Default`: every action Ask, no rules, no roots, nothing refused: the "ask for everything" used before the first `set_policy`. |
| `Call` | `kind: PermissionKind`, `command: Option<String>`, `paths: Vec<PathBuf>` | Built by the driver from the request and its tool call. |
| `Decision` | `Allow { reason }`, `Ask`, `Deny { reason }` | `reason: String` (R11). |

Functions:

- `PermissionValues::combine(layers: &[(LayerSource, PermissionLayer)], folder: Option<&Path>) -> PermissionValues` (R4); `coris_ui` wraps the result in a `Policy` with the roots and the workdir. User rules with `folder` are kept only when `folder` is the session's folder.
- `Policy::decide(&self, call: &Call) -> Decision` (FR-006):
  1. Deny rules, and actions resolving to Deny;
  2. restricted folder (Edit or Command in an untrusted root or workdir → Deny);
  3. Allow rules (commands);
  4. the mode applied to the action levels (FR-012);
  5. otherwise Ask.
- `effective(mode, action, level) -> Level`:
  - Ask: Edit, RunCommand and GitPush become at least Ask; the others keep their level.
  - AcceptEdits: Edit goes from Ask to Allow.
  - Auto: every level that is not Deny becomes Allow.
  - Deny always stays Deny.
- `split_command(line) -> Split { commands: Vec<String>, opaque: bool, inner: Vec<String> }` (R7).
- `matches(pattern, command) -> bool` (R7).
- `always_rules(line) -> Vec<String>`: the "Allow always" prefixes (R9).

## `coris_agent` changes outside the module

- `PermissionKind`: adds `Read` and `Fetch` (R6).
- `PermissionRequest.reason: Option<String>`: `#[serde(default)]` (R11).
- `AgentProcess::set_policy(&self, session: &SessionId, policy: Policy)`, backed by `AgentCommand::SetPolicy`. The driver's `Session` gains `policy: Policy`.

State transitions of a request:
- `Pending → Decided | Cancelled`, as before.
- New: a request decided by the policy is created already `Decided { option, kind }` with `reason: Some(…)`. A policy that says Deny when the agent offers no reject option answers Cancelled and is recorded `Cancelled` with the reason.

## `coris_settings`

- `SettingsStore::layer_value(&self, scope: Scope<'_>, key: &str) -> Option<&Value>`: the value at a dotted key in that one layer, without merging. `None` for a missing key or layer.

## `coris_ui` page state

`PermissionsPage` (field `permissions_page` of `Shell`):

| Field | Type | Notes |
|---|---|---|
| `pattern` | `Option<Entity<InputState>>` | The add-rule field; cleared after "+ Allow"/"+ Deny". Parse problems are recomputed each frame from the layers. |

Everything else is read each frame:
- the scope comes from General's shared scope (`014`);
- the values, origins and preview come from `SettingsStore` (`resolve` is not used for `permissions`, see R3);
- trust comes from `StateStore`.

## Validation rules

- A pattern is trimmed. "+ Allow"/"+ Deny" do nothing when it is empty, or when the same kind and pattern already exist in that layer (edge cases).
- A trusted state is never read from a file inside a folder (FR-009). Only `StateStore` holds it.
- No field on the page holds or displays a credential (FR-011).
