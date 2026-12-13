---

description: "Task list for the Permissions page of Settings"
---

# Tasks: Settings, Permissions page

**Input**: Design documents from `specs/015-settings-permissions/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13, design `8ccec54`), research.md (R1–R13), data-model.md, contracts/ui.md, contracts/core.md, quickstart.md

**Tests**: Requested by constitution II and the spec's SC-003–SC-005.
- Core logic gets unit tests in `coris_agent::permissions` and `coris_settings`, plus a driver test with the fake agent (R13).
- Interaction gets window tests in `crates/coris_ui/src/permissions_view.rs` and `crates/coris_ui/src/chat.rs`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 mode and actions (P1), US2 command rules (P1), US3 trusted folders (P1), US4 real decisions (P2)

---

## Phase 1: Setup

No new dependency, crate or tooling (plan, Technical Context). Nothing to set up.

---

## Phase 2: Foundational (core, blocks every story)

- [X] T001 [P] Layer read, in `crates/coris_settings/src/layers.rs`.
  - Add `SettingsStore::layer_value(scope, key) -> Option<&Value>` per contracts/core.md "`coris_settings`": the value at a dotted key in that one layer, no merge (reuse the `has_path` walk).
  - Tests: a key set only in the project layer is `None` at User and Workspace and `Some` at the project; a missing project or key gives `None`.
- [X] T002 [P] Permission types and layer parsing, in a new `crates/coris_agent/src/permissions.rs` (declare `pub mod permissions` in `crates/coris_agent/src/lib.rs`).
  - Add `Mode`, `Level`, `Action` (with `key()` and `ALL` in page order), `RuleKind`, `Rule`, `LayerSource`, `PermissionLayer` per data-model.md "`coris_agent::permissions`" (`Mode` and `Level` serde snake_case, strictness order as listed; `Rule.folder` optional).
  - `PermissionLayer::parse(&Value) -> (PermissionLayer, Vec<String>)`: per-field lenient parse. An invalid mode or action value counts as Ask and adds a problem `"permissions.<key>: …"`. An invalid rule entry is skipped with a problem. An empty or whitespace pattern is skipped (data-model.md "Validation rules").
  - Tests: a full object reads back; `"edit": "maybe"` is Ask with one problem; a rule without `pattern` is skipped; `{}` gives no values and no problems.
- [X] T003 Merge, in `crates/coris_agent/src/permissions.rs` (R4, R5; FR-014).
  - `Policy` per data-model.md `Policy` (fields and `Default` = ask for everything).
  - `Policy::combine(layers, folder, roots, workdir, workdir_trusted)`: the defaults of R5 first, then each layer in order. `LayerSource::User` and `Folder { trusted: true }` replace values; `Workspace` and `Folder { trusted: false }` apply only stricter ones.
  - Rules: Deny rules from every layer. Allow rules from the user layer (a rule with `folder` only when it equals `folder`) and from a trusted folder layer.
  - Add `may_loosen(LayerSource)`, `Policy::mode()` and `Policy::level(action)`.
  - Tests:
    - the defaults with no layers;
    - a workspace layer's `edit: "allow"` is ignored and its `edit: "deny"` applies;
    - an untrusted folder's `mode: "auto"` is ignored, a trusted folder's applies;
    - a workspace Allow rule is ignored and its Deny rule kept;
    - a pinned user rule applies only to its folder.
- [X] T004 Command splitting and matching, in `crates/coris_agent/src/permissions.rs` (R7; FR-013).
  - `split_command(line)`: quotes, backslash, separators `&&` `||` `;` `|` `&` newline. Mark the line opaque on `$(`, `` ` ``, `<(`, `>(` or a leading `(`, and collect the inner text split as commands for the Deny check.
  - `matches(pattern, command)`: whitespace collapsed, whole-command glob with `*`, and a trailing ` *` that also matches nothing.
  - `always_rules(line)` (R9).
  - Tests:
    - `cargo test *` matches `cargo test` and `cargo test --release`, not `cargo testing`;
    - `cargo test && rm -rf ~` gives two commands;
    - `echo "a && b"` gives one;
    - `echo $(rm -rf x)` is opaque, with inner `rm -rf x`;
    - `always_rules("cargo test --release")` is `["cargo test *"]`, `always_rules("ls -la")` is `["ls *"]`, `always_rules("./run.sh")` is `["./run.sh *"]`;
    - an opaque line gives no rule.
- [X] T005 Decision, in `crates/coris_agent/src/permissions.rs` (R6, R8; FR-006, FR-007, FR-012).
  - `Call` and `Decision` per data-model.md (`Decision.reason` texts as research R11).
  - `Policy::decide(&Call)`, in FR-006's order: Deny rules and Deny levels, then restricted roots or workdir for Edit/Command, then Allow rules for commands, then the mode applied to the levels, then Ask.
  - Paths are joined to `workdir` when relative and normalized lexically. A path outside every root and the workdir adds OutsideWorkspace. A `git push` segment adds GitPush. `Other` always asks. Several actions: the strictest one wins.
  - Tests (SC-004):
    - a Deny rule over an Allow action;
    - an Allow rule over an Ask action;
    - an Allow rule still allows under mode Ask;
    - a restricted workdir under Auto denies an edit and a command but allows a read;
    - an edit in a restricted second root is denied from a trusted workdir;
    - each mode against Edit and Command;
    - `cargo test && rm -rf ~` with only `cargo test *` asks;
    - with a `rm -rf *` Deny rule, it denies;
    - a read outside the workspace denies by default;
    - `Other` asks under Auto;
    - `Policy::default()` asks for everything.

**Checkpoint**: `cargo test -p coris_settings -p coris_agent` passes; the app builds unchanged.

---

## Phase 3: User Story 1: Mode and actions (P1) 🎯 MVP

**Goal**: Settings › Permissions shows the mode and the six actions at the selected scope, writes them under `permissions`, and shows the preview, marks and the disabled looser options.

**Independent test**: At the User scope pick Accept edits and set "Push to a remote" to Deny: the hint, the Deny color, the preview and `settings.json` follow. At the Workspace scope, looser options are disabled with the tooltip.

- [X] T006 [US1] Page skeleton, in a new `crates/coris_ui/src/permissions_view.rs` (declare the module and a `permissions_page: PermissionsPage` field on `Shell` in `crates/coris_ui/src/lib.rs`; route `SettingsSection::Permissions` to `permissions_page(cx)` in `crates/coris_ui/src/settings_view.rs`).
  - Layout per contracts/ui.md "Layout": General's `scope_row`, heading and description, two columns (right one 340 wide, 24 apart).
  - Add `PERM_*` tokens to `crates/coris_ui/src/theme.rs` only where no existing size matches (rows 42/38/34/36, right column 340).
- [X] T007 [US1] Layer helpers, in `crates/coris_ui/src/permissions_view.rs`.
  - `Shell::permission_layers(scope)`: the `(LayerSource, PermissionLayer)` list for a scope, from `SettingsStore::layer_value(…, "permissions")`, with each folder's trust read from `StateStore::is_trusted`.
  - Parse problems go to `PermissionsPage.errors` (data-model.md `PermissionsPage.errors`) and appear in the settings error banner.
  - The value at a scope comes from `Policy::combine` over the layers up to that scope.
- [X] T008 [US1] Mode and actions, in `crates/coris_ui/src/permissions_view.rs`, per contracts/ui.md "Segmented controls".
  - A local segmented-control helper; ids `perm-mode-*`, `perm-action-<key>-*`; the three mode hints; the Allow/Ask/Deny colors.
  - A click writes `permissions.<key>` at the selected scope with `SettingsStore::write`.
  - Dot, "From …" and Reset come from General's row marks with `origin(scope, "permissions.<key>")`.
  - At a scope where `may_loosen` is false, options looser than the inherited value are drawn `SUBTLE`, do nothing and carry the tooltip "Only the user settings or a trusted folder can allow more".
- [X] T009 [US1] SAVED AS and status line.
  - In `crates/coris_ui/src/permissions_view.rs`: the code block per contracts/ui.md "Saved as" (comment line with the scope's file, then `"permissions"` with the mode and six actions resolved at the scope).
  - In `crates/coris_ui/src/lib.rs`: the status line "Saved to <file>" for the Permissions section, as General's.
- [X] T010 [US1] Window tests in `crates/coris_ui/src/permissions_view.rs` (SC-003, using General's `open_two`/`open_page` helpers):
  - opening Permissions shows the default hint and Read on Allow;
  - picking Auto changes the hint and writes `"mode": "auto"` to the user file;
  - Deny on `git_push` is in the file and the preview;
  - Reset removes the key;
  - at the Workspace scope, clicking a looser option writes nothing.

**Checkpoint**: US1 works alone; no agent behavior has changed yet.

---

## Phase 4: User Story 2: Command rules (P1)

**Goal**: Rules list, add and remove at the selected scope, with their scope and the disabled states of FR-014.

**Independent test**: Add `rm -rf *` as Deny and `cargo test *` as Allow at the User scope, add the same one again, then remove one: the list and `settings.json` follow, with no duplicate.

- [X] T011 [US2] Rules card, in `crates/coris_ui/src/permissions_view.rs`, per contracts/ui.md "Command rules".
  - Rows `perm-rule-<n>` for the rules that apply at the scope, with their scope label (data-model.md `Rule.folder` → folder name; layer → "User" / "Workspace" / folder).
  - An inherited rule's "×" is disabled with the tooltip "Set in <scope>"; an ignored Allow rule's kind is drawn `SUBTLE` with its tooltip.
  - The add row: `perm-rule-pattern` with placeholder `npm run *` in `PermissionsPage.pattern` (data-model.md `PermissionsPage.pattern`), "+ Allow"/"+ Deny", and the note.
- [X] T012 [US2] Add and remove, in `crates/coris_ui/src/permissions_view.rs`.
  - Read the scope's `permissions.rules` array with `layer_value`, append `{kind, pattern}` or remove the entry, and write the array back with `SettingsStore::write`.
  - An empty or duplicate pattern does nothing (data-model.md "Validation rules"); the field empties after an add.
  - "+ Allow" is disabled where `may_loosen` is false.
- [X] T013 [US2] Window tests in `crates/coris_ui/src/permissions_view.rs`:
  - add Deny and Allow and see the rows and the file;
  - a duplicate is kept once;
  - an empty field adds nothing;
  - "×" removes;
  - a workspace-scope rule shows "Workspace";
  - "+ Allow" at the Workspace scope adds nothing.

---

## Phase 5: User Story 3: Trusted folders (P1)

**Goal**: One switch per workspace folder, saved in the state database and shared with the git panel.

**Independent test**: Switch a folder to Trusted and back: the label and description follow, `StateStore::is_trusted` follows, the git panel's source for that folder follows, and nothing is written inside the folder.

- [X] T014 [US3] Trust card, in `crates/coris_ui/src/permissions_view.rs`, per contracts/ui.md "Trusted folders".
  - Rows `perm-trust-<n>` with the name, the description, "Trusted"/"Restricted" and the switch.
  - A flip calls `StateStore::set_trusted` and refreshes the git panel's sources (the same path as the `TrustFolder` event in `crates/coris_ui/src/lib.rs`).
  - A failed save shows "Could not save the trusted folder: …" in the same way as that event.
- [X] T015 [US3] Window tests in `crates/coris_ui/src/permissions_view.rs`:
  - a flip changes the label and the description and `is_trusted`;
  - the git panel then runs a write without the trust dialog (not tested here: the fixture's folders are not repositories; the switch goes through `sync_git`, the same path the panel's own trust uses);
  - the folder has no new file;
  - the workspace-scope tooltip lifts on a folder scope once the folder is trusted (US1 × US3).

---

## Phase 6: User Story 4: The permissions decide real tool calls (P2)

**Goal**: The driver answers Allow and Deny from the session's policy, keeps it current, records why, and "Allow always" adds rules.

**Independent test**: With a Deny rule `rm -rf *`, the fake agent's `rm -rf build` request is refused with no pending card. With "Run terminal commands" on Ask, an unmatched command shows the card. Changing a value while the session runs changes the next answer.

- [X] T016 [US4] Request kinds and reason, in `crates/coris_agent/src/conversation.rs` and `crates/coris_agent/src/acp.rs`.
  - Add `PermissionKind::Read` and `PermissionKind::Fetch`, and `PermissionRequest.reason: Option<String>` with `#[serde(default)]` (data-model.md "`coris_agent` changes outside the module").
  - Map the ACP tool kinds per research R6 in `permission_kind`.
  - Fix the matches in `crates/coris_ui/src/chat.rs` and the test builders (`saved.rs`, `conversation.rs`, `testing.rs`).
  - Test: a saved transcript without `reason` still loads.
- [X] T017 [US4] Policy in the driver, in `crates/coris_agent/src/driver.rs`.
  - Add `AgentCommand::SetPolicy`, `AgentProcess::set_policy` (contracts/core.md) and `Session.policy: Policy` (default asks).
  - In `fn permission`, after the tool-call update, build `Call` from the kind, the tool call's command, locations and diff paths, and call `decide`. Act per contracts/core.md "Behavior":
    - Allow with `AllowOnce`: reply, and push the request already `Decided` with `reason`;
    - Deny: `RejectOnce`, else `RejectAlways`, else Cancelled, recorded with `reason`;
    - otherwise: today's pending path.
  - No NeedsApproval for decided requests.
- [X] T018 [US4] Driver tests with the fake agent, in `crates/coris_agent/src/driver/tests.rs` (the in-process harness that already covers permission requests) (SC-005):
  - a Deny rule answers with the reject option and leaves no pending permission;
  - an Allow rule answers `AllowOnce`;
  - an Ask leaves it pending;
  - `set_policy` between two requests changes the second answer;
  - an Allow without an `AllowOnce` option stays pending.
- [X] T019 [US4] Sending policies, in `crates/coris_ui/src/agent_sessions.rs`, `crates/coris_ui/src/permissions_view.rs`, `crates/coris_ui/src/workspace_actions.rs` and `crates/coris_ui/src/lib.rs` (R2, R8, R10).
  - `Shell::policy_for(session)`: the layers at the session's folder scope; roots are the workspace folders with their trust; workdir is the session's workdir; the folder's trust also serves a worktree session.
  - Call `set_policy` after `open`/`open_after`.
  - `Shell::refresh_policies()` re-sends every session's policy. Call it from `apply_settings_change`, from this page's writes and trust flips, from the git panel's `TrustFolder` event and from the worktree trust dialog.
- [X] T020 [US4] Chat, in `crates/coris_ui/src/chat.rs`, per contracts/ui.md "Permission card (chat) changes".
  - A request with `reason` is drawn compact with the reason and no buttons.
  - Titles for `Read` and `Fetch`.
  - Picking an `AllowAlways` option on a Command request also appends `always_rules(command)` to the user layer's `permissions.rules`, each with `folder` set to the session's folder (data-model.md `Rule.folder`; research R9), skipping duplicates, then refreshes policies.
- [X] T021 [US4] Window tests in `crates/coris_ui/src/chat.rs` or `crates/coris_ui/src/agent_sessions.rs`, with the in-process fake agent:
  - a decided request shows its reason and no buttons, and the session never shows NeedsApproval;
  - "Always allow" on `npm run lint` adds `npm run *` pinned to the folder, which then shows on the Permissions page with the folder's name;
  - in a restricted folder, an edit request is refused with the restricted text.

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T022 [P] Visual mode: add `permissions` to `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`. Take the shot (quickstart §2) and compare with `SettingsPermissions.dc.html` at 1440×900 (SC-002). Record any difference in the spec's "Deviations from the design" table in `specs/015-settings-permissions/spec.md`.
- [X] T023 [P] `docs/ARCHITECTURE.md`:
  - the Agents "Permissions" bullet describes automatic answers from the user's settings, tighten-only layers and the restricted-folder rule;
  - the `coris_agent` row mentions the permissions module;
  - the settings section notes that `permissions` merges by its own rules.
- [X] T024 Gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (SC-001). Walk quickstart §3 as far as the environment allows and say which steps were not run.

---

## Dependencies & Execution Order

- **Phase 2**:
  - T001 and T002 are parallel;
  - T003, T004 and T005 follow T002 in order (same file).
- **US1** (T006–T010) needs T001–T003.
- **US2** (T011–T013) needs US1's page (T006, T007) and T003.
- **US3** (T014–T015) needs T006.
- **US4**:
  - T016 needs only Phase 2;
  - T017 needs T005 and T016;
  - T018 needs T017;
  - T019 needs T007 and T017;
  - T020 needs T016 and T019;
  - T021 needs T020 and US2.
- **Polish** comes after all stories.

### Parallel opportunities

- T001 ∥ T002.
- After Phase 2:
  - US1/US2/US3 work in `permissions_view.rs` is sequential;
  - T016–T018 (core, `coris_agent`) can run alongside the UI stories.
- T022 ∥ T023.

```text
Phase 2:  T001 ─┐
          T002 ─┴─ T003 ─ T004 ─ T005
UI:       T006 ─ T007 ─ T008 ─ T009 ─ T010 ─ T011 ─ T012 ─ T013 ─ T014 ─ T015
Core US4: T016 ─ T017 ─ T018                       (parallel to UI)
Join:     T019 ─ T020 ─ T021 ─ T022 ∥ T023 ─ T024
```

## Implementation Strategy

1. **MVP** = Phase 2 + US1: the page writes real values. Nothing is decided automatically yet, which is safe.
2. US2 and US3 complete the page.
3. US4 turns the values into decisions. It changes agent behavior, so land it with its driver and window tests in the same change.
4. Run the gates after each phase scoped to the touched crates, and once in full at T024.

Note: R8 follows the spec as written. Edits and commands in a restricted folder are refused in every mode. If that changes before T017/T019, only `Policy::decide`'s restricted step and its tests change.
