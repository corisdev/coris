# Implementation Plan: Settings, Permissions page

**Branch**: `feat/015-settings-permissions` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/015-settings-permissions/spec.md` (clarified 2026-12-13; the remaining open points are decided in research.md).

**Design reference**: `shoaldev/shoal-design` @ `8ccec54`, `screens/SettingsPermissions.dc.html`. Since `c6021cd` only the window chrome of this screen changed.

## Summary

A Permissions page in Settings, plus Coris's own decisions on agents' permission requests.

- **The page** (US1–3): the default mode, six actions as Allow / Ask / Deny, command rules and trusted folders, with General's scope chips and layering marks (`014`). Values are written under `permissions` in the selected scope's JSON layer (FR-008). Trust is written to the state database, the same store the git panel uses (US3.3).
- **Decisions** (US4): `coris_agent::permissions` merges the layers under the tighten-only rule (FR-014, R4), splits command lines (FR-013, R7) and decides each request in FR-006's order. The driver answers Allow and Deny itself, before any card is shown (R1). `coris_ui` re-sends each session's `Policy` on open, on every settings change and on every trust change, so running sessions follow at once (US4.7, R2).
- **"Allow always"** on a command card adds rules to the user layer, pinned to the session's folder (R9).

Changes by crate:

- **`coris_agent`**:
  - new module `permissions.rs` with `Mode`, `Level`, `Action`, `Rule`, `PermissionLayer`, `LayerSource`, `Policy`, `Call`, `Decision`, the splitter, `always_rules` and unit tests;
  - `PermissionKind` gains `Read` and `Fetch`; `PermissionRequest.reason`;
  - `AgentProcess::set_policy` and its `AgentCommand`;
  - the driver decides before pushing a request.
- **`coris_settings`**: `SettingsStore::layer_value`.
- **`coris_ui`**:
  - new module `permissions_view.rs`: the page, rules, trust switches, policy building, window tests;
  - `settings_view.rs`: routes `SettingsSection::Permissions`;
  - `agent_sessions.rs`: `set_policy` on open and refresh, "Allow always" rules;
  - `chat.rs`: compact decided card with its reason, titles for the new kinds;
  - `workspace_actions.rs`: `apply_settings_change` refreshes policies;
  - `lib.rs`: the trust event refreshes policies; the status line;
  - `theme.rs` tokens if needed; `visual.rs` and `examples/shot.rs` gain a `permissions` mode.
- **`docs/ARCHITECTURE.md`**: the "Permissions" bullet changes from "nothing is approved automatically" to "decided by the user's standing settings, else asked"; the permissions module; trust on the Settings page.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. Existing: `serde`/`serde_json`, `agent-client-protocol` (inside `coris_agent` only), `rusqlite` through `coris_workspace::StateStore`, gpui-component's `Input` in `coris_ui`.

**Storage**:
- The settings layers of `007` for `permissions.*`. User rules may carry `folder` (R9).
- Trusted folders: the existing `trusted_folder` table, through `StateStore::is_trusted` / `set_trusted`. No schema change.
- Saved sessions: `PermissionRequest.reason` is a serde-default field, so old transcripts load.

**Testing**:
- `coris_agent::permissions` unit tests (SC-004).
- A driver test with the fake agent (SC-005).
- `coris_settings` unit test for `layer_value`.
- `coris_ui` window tests (SC-003). See R13.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace.

**Performance Goals**:
- A decision is a few string matches per request, with no I/O in the driver.
- A page change is in its file within one second (synchronous write, as `014`).
- Policies are rebuilt from in-memory layers, plus one `is_trusted` query per workspace folder.

**Constraints**:
- Nothing is allowed that the user did not allow (constitution III): every uncertain path falls back to Ask.
  - Opaque command lines never match Allow.
  - Unknown tool kinds ask.
  - Invalid values count as Ask.
  - The default `Policy` asks for everything.
- Coris never answers with `AllowAlways` for the user.
- Trust is never read from a settings layer (FR-009).
- No ACP type leaves `coris_agent` (constitution V).
- `std::path` only. Paths are normalized lexically, without a shell or any separator assumption.

**Scale/Scope**:
- About 500 lines in `coris_agent` (module plus driver changes) with tests.
- About 20 lines in `coris_settings`.
- One UI module of about 900 lines with window tests; small edits to `agent_sessions.rs`, `chat.rs`, `settings_view.rs`, `workspace_actions.rs`, `lib.rs` and the visual tooling.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The merge, the splitter and the decision live in `coris_agent`; the generic layer read lives in `coris_settings`. `coris_ui` collects layer values and trust, builds the `Policy` through `Policy::combine`, draws and forwards clicks. |
| II. Core logic tested | Pass. Unit tests cover every decision path of SC-004; the driver test with the fake agent covers live policy changes; window tests cover the page (R13). |
| III. Untrusted code | Pass, with one deliberate allowance. Coris now answers some requests without asking, but only from values the user set, or defaults that execute nothing. Read Allow matches the file reads `027` already serves (R5). Workspace and untrusted folder layers can only tighten (R4). Trust lives only in the state database. Auto is never chosen for the user. |
| IV. No credentials | Pass. The page shows modes, patterns and folder names only. |
| V. Protocol types contained | Pass. `PermissionKind`, `Call`, `Policy` and `Decision` are Coris types; the ACP mapping stays in `acp.rs`. |
| VI. Simplicity | Pass. No new crate, trait or dependency. The schema, merge and decision share one module instead of being split across crates (R3). The splitter is a small hand-written subset of shell whose failure mode is "ask" (R7). The segmented control stays local to the page until it has a second user (R12). |

Re-check after Phase 1: unchanged, all pass. `docs/ARCHITECTURE.md` must be updated in the same change: the Permissions bullet now describes automatic answers from the user's settings.

## Project Structure

### Documentation (this feature)

```text
specs/015-settings-permissions/
├── plan.md              # This file
├── research.md          # Decisions R1–R13
├── data-model.md        # permissions key, coris_agent types, page state
├── quickstart.md        # Gates, shot, checks by hand
├── contracts/
│   ├── ui.md            # Page ids, controls, disabled states, preview, chat card
│   └── core.md          # coris_agent::permissions, set_policy, layer_value
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/
├── coris_agent/src/
│   ├── permissions.rs                # new: types, combine, split, match, decide, always_rules; tests
│   ├── conversation.rs               # PermissionKind::{Read, Fetch}; PermissionRequest.reason
│   ├── acp.rs                        # ACP tool kind → PermissionKind (Read/Search, Fetch)
│   ├── driver.rs                     # AgentCommand::SetPolicy; Session.policy; decide in fn permission
│   ├── lib.rs                        # pub mod permissions; re-exports
│   └── testing.rs / tests/process.rs # fake-agent test of policy answers
├── coris_settings/src/layers.rs      # layer_value; test
└── coris_ui/src/
    ├── permissions_view.rs           # new: page, PermissionsPage, policy_for(session), window tests
    ├── settings_view.rs              # route Permissions
    ├── agent_sessions.rs             # set_policy on open/refresh; Allow always → rules
    ├── chat.rs                       # compact decided card; Read/Fetch titles
    ├── workspace_actions.rs          # apply_settings_change → refresh policies
    ├── lib.rs                        # mod, field, trust event → refresh, status line
    ├── theme.rs                      # PERM_* sizes if needed
    └── visual.rs, examples/shot.rs   # permissions mode
docs/ARCHITECTURE.md                  # Permissions bullet, module, trust on the page
```

**Structure Decision**: No new crate. Decisions are a module of the crate that owns agent sessions; the page is a module of `coris_ui`, next to `general_view.rs` and `git_settings_view.rs`.

## Complexity Tracking

No constitution violation to justify.

Note for review: R8. Folders start untrusted, and the spec refuses edits and commands in a restricted folder. Until the user trusts a folder, agents there can read but not edit or run commands. The refusal names the folder and where to trust it.
