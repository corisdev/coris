# Core contract: permission decisions

Public API added to core crates (types in `data-model.md`).

## `coris_agent`

```rust
pub mod permissions {
    pub enum Mode { Ask, AcceptEdits, Auto }
    pub enum Level { Allow, Ask, Deny }
    pub enum Action { Read, Edit, RunCommand, Network, OutsideWorkspace, GitPush }
    pub enum RuleKind { Allow, Deny }
    pub struct Rule { pub kind: RuleKind, pub pattern: String, pub folder: Option<PathBuf> }
    pub struct PermissionLayer { /* lenient per-field parse of one layer's `permissions` */ }
    pub enum LayerSource { User, Workspace, Folder { trusted: bool } }
    pub struct Policy { /* see data-model.md */ }
    pub struct Call { pub kind: PermissionKind, pub command: Option<String>, pub paths: Vec<PathBuf> }
    pub enum Decision { Allow { reason: String }, Ask, Deny { reason: String } }

    impl PermissionLayer {
        pub fn parse(value: &serde_json::Value) -> (PermissionLayer, Vec<String> /* problems */);
    }
    impl Policy {
        pub fn decide(&self, call: &Call) -> Decision;
    }
    impl PermissionValues {
        pub fn combine(layers: &[(LayerSource, PermissionLayer)], folder: Option<&Path>) -> PermissionValues;
        pub fn level(&self, action: Action) -> Level;
    }
    /// What a scope inherits, for disabling looser options on the page.
    pub fn may_loosen(source: LayerSource) -> bool;
    pub fn always_rules(line: &str) -> Vec<String>;
    /// A request path as the disk names it (canonical, or its parent canonical).
    pub fn resolve_path(workdir: &Path, path: &Path) -> PathBuf;
}

impl AgentProcess {
    pub fn set_policy(&self, session: &SessionId, policy: permissions::Policy);
}
```

### Behavior

- `decide` follows FR-006 in order; see research R6–R8.
- `combine` follows R4. Layers are passed in order user, workspace, folder; missing layers are left out.
- Driver (R1):
  - On `request_permission`, it builds a `Call` from the request (kind, the tool call's command, locations and diff paths) and decides.
  - **Allow** with an `AllowOnce` option: reply with it, and push the request `Decided` with `reason`.
  - **Allow** without an `AllowOnce` option: treated as Ask (Coris never picks `AllowAlways` for the user).
  - **Deny**: reply `RejectOnce`, else `RejectAlways`, else Cancelled; push it `Decided`/`Cancelled` with `reason`.
  - **Ask**: unchanged from `027`.
- `set_policy` replaces the session's policy; the next request uses it. An unknown session is ignored.

## `coris_settings`

```rust
impl SettingsStore {
    /// The value at dotted `key` in the one layer at `scope`; no merge.
    pub fn layer_value(&self, scope: Scope<'_>, key: &str) -> Option<&serde_json::Value>;
}
```

## Unchanged guarantees

- No ACP type in the public API (constitution V): `PermissionKind`, `Call` and `Policy` are Coris types.
- `coris_agent` gains no dependency.
- Trust is never read from a settings layer (FR-009). `coris_ui` passes it from `StateStore`.
