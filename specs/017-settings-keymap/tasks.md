---

description: "Task list for the Keymap page of Settings"
---

# Tasks: Settings, Keymap page

**Input**: Design documents from `specs/017-settings-keymap/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13), research.md (R1–R12), data-model.md, contracts/ui.md, quickstart.md

**Tests**: Requested by constitution II and SC-003/SC-004. Core logic gets unit tests in `coris_settings`. Interaction gets window tests in `crates/coris_ui/src/keymap_view.rs`, which use a temporary user folder whose `keymap.json` produces the changed, conflicting and unset states (R1).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2 or US3 from spec.md

---

## Phase 1: Foundational (core)

- [X] T001 New module `crates/coris_settings/src/keymap.rs`, exported as `pub mod keymap` from `lib.rs`. Add:
  - `KeymapEntry` (data-model.md `KeymapEntry.keys`, `KeymapEntry.action`, `KeymapEntry.when`, with `when` omitted when `None`);
  - `Skipped` (data-model.md `Skipped.index`, `Skipped.reason`);
  - `read_keymap(path)`, which parses JSONC with the parser `layers.rs` uses;
  - `write_keymap(path, entries)`, through `write_atomic` (made `pub(crate)` in `write.rs`).

  Tests:
  - a missing file gives no entries;
  - comments and trailing commas are read;
  - a non-array file gives one skip "not a list";
  - a non-object element, a missing `keys` and a missing `action` are each skipped with their index and reason while the others are read;
  - a write then a read returns the same entries.
- [X] T002 In `crates/coris_settings/src/keymap.rs`, add:
  - `DefaultBinding`, `Source` and `Row`;
  - `resolve(defaults, user)`, per data-model.md `Row.keys`, `Row.when`, `Row.default_keys`, `Row.source` and `Row.conflict`, with the overlap rule of R5 (empty or `Shell` overlaps everything; otherwise equal text).

  Tests:
  - Default, User and Not set rows;
  - the last of two user entries for one action is used;
  - a user entry equal to the default reads Default;
  - a conflict between two global rows, and between `Shell` and `Terminal`;
  - no conflict between `Terminal` and `GitPanel`;
  - user entries for unknown actions make no row.
- [X] T003 In `crates/coris_settings/src/keymap.rs`, add:
  - `Filter`, `Query`, `counts(rows)` and `filter_rows(rows, labels, filter, query)`, per data-model.md Filter and query;
  - `set_binding` and `reset`, per data-model.md Changes;
  - `key_caps(keys, mac)`, per R8.

  Tests:
  - name search ignores case;
  - a key query matches equal keys and chords that start with it (`ctrl-k` finds `ctrl-k s`), and nothing else;
  - Changed and Conflicts keep the right rows, while the counts describe the whole keymap;
  - set adds an entry last, replaces an action's earlier entries, and removes them when the keys equal the default;
  - reset removes the action's entries and keeps the order of the others;
  - caps for `ctrl-shift-p`, `cmd-alt-b`, `ctrl-k s`, `ctrl-enter` and `` ctrl-` `` on both platforms.
- [X] T004 [P] In `crates/coris_workspace/src/palette.rs`, add `Scope::Files`. It allows only `Group::Files` and is not reachable through a typed prefix. Test: `Scope::Files.allows` accepts only Files.

**Checkpoint**: `cargo test -p coris_settings keymap` and `cargo test -p coris_workspace palette` pass.

---

## Phase 2: Foundational (UI plumbing, needed by every story)

- [X] T005 In `crates/coris_ui/src/theme.rs`, add `KEYMAP_*` tokens from contracts/ui.md, Visual contract:
  - search size;
  - segment height and padding;
  - header, group and row heights;
  - column widths 270 / 190 / 70 / 52;
  - key-cap size, padding and radius, and the 2 px bottom edge;
  - recording-box height and the dot;
  - the conflict gap;
  - row padding 14 and gap 12.
- [X] T006 Add the three new actions and New session. All take effect at once; tests are in T008.
  - `crates/coris_ui/src/lib.rs`: `shell::ToggleSessionsSidebar` and `shell::ToggleRightSidebar`, bound with no context to `cmd-b`/`ctrl-b` and `cmd-alt-b`/`ctrl-alt-b`. Add `Shell` flags `sessions_hidden` and `right_hidden`, with `toggle_sessions_sidebar` and `toggle_right_sidebar`. When the Chat tab is split, the right toggle flips the split's sidebar instead (R9). `render` leaves out the hidden sidebar.
  - `crates/coris_ui/src/palette.rs`: `palette::GoToFile`, on `cmd-p`/`ctrl-p`, opens the palette with `Scope::Files`.
  - The module that owns the New session dialog (`crates/coris_ui/src/new_session.rs` or `agent_sessions.rs`): `agent::NewSession`, with no binding, opens the New session dialog.
  - `crates/coris_ui/src/terminals.rs`: on Linux, add `ctrl-b`, `ctrl-alt-b` and `ctrl-p` to `KEYS_FOR_PROGRAMS`.
- [X] T007 New module `crates/coris_ui/src/keymap_view.rs` holding:
  - `CATALOGUE`, per data-model.md Catalogue and R10, and the When labels of contracts/ui.md;
  - the `KeymapBase` global;
  - `keymap_view::init`, which runs last in both init lists and takes the snapshot (R4);
  - `default_bindings(cx) -> Vec<DefaultBinding>`, read from the snapshot;
  - `Shell::apply_keymap(cx)`, which reads `keymap.json` next to the user `settings.json`, clears GPUI bindings, re-adds the base minus rebound actions, and adds the user entries in file order. An unknown action or unreadable keys add a `Skipped` (data-model.md `Skipped.reason`).

  Also add `Shell.keymap: KeymapPage` (data-model.md KeymapPage). `Shell::new` calls `apply_keymap`, and a change of `keymap.json` in the watched settings folder calls it again (R11).
- [X] T008 Window tests in `crates/coris_ui/src/keymap_view.rs`:
  - every `CATALOGUE` name builds an action;
  - every catalogue action except New session has a default binding;
  - Ctrl B, then Ctrl Alt B, hides and shows each sidebar (the split case included);
  - Ctrl P opens the palette with only FILES;
  - on Linux, `ctrl-b`, `ctrl-alt-b` and `ctrl-p` resolve to `NoAction` in the Terminal context;
  - a user entry in `keymap.json` written before the window opens takes effect, and the replaced default keys no longer run the action;
  - an entry with an unknown action is skipped while the others apply.

**Checkpoint**: `cargo test -p coris_ui keymap` passes. The window obeys `keymap.json`.

---

## Phase 3: User Story 1, find an action and its keys (P1)

**Goal**: the page lists the keymap with search and filters.

**Independent test**: open Keymap, search by name and by keys, and switch filters.

- [X] T009 [US1] In `crates/coris_ui/src/keymap_view.rs`, add `Shell::keymap_page`, routed from `settings_view::settings_body` for `SettingsSection::Keymap`. It renders, with the ids and values of contracts/ui.md:
  - the scope line, heading and description;
  - the toolbar: search field, segments with counts from `counts`, the "VS Code ▾" chip that opens nothing (FR-006), and "Open keymap.json";
  - the skipped lines;
  - the card with its header, the six group rows and the action rows (label, key caps from `key_caps` with "then", the When label, the Source);
  - the footer text of spec US1.8, with singular "conflict" when the count is 1.
- [X] T010 [US1] In `crates/coris_ui/src/keymap_view.rs`, wire search and filters:
  - typing filters by name;
  - while the search field has focus, a key-down with Ctrl, Alt or ⌘ sets `keys_query` and stops propagation, through the interceptor (R7);
  - the segments set `filter`;
  - an empty result keeps the group rows and the footer counts.
- [X] T011 [US1] Window tests:
  - the page's parts and sizes (header 30, group 26, row 31, key cap 20 high, search 300×28);
  - the groups, in order;
  - searching `split` keeps Split right only;
  - pressing Ctrl K in the field keeps Open command palette only, and the palette does not open;
  - Changed and Conflicts, with counts, from a `keymap.json` that makes one change and one conflict;
  - the footer text;
  - New session shows "+ Add" and "Not set".

**Checkpoint**: US1 acceptance scenarios 1–8 pass.

---

## Phase 4: User Story 2, record, add and reset (P1)

**Goal**: change a binding, see conflicts, and go back to the default.

**Independent test**: record a clashing binding, see the warning, reset it, and add keys to New session.

- [X] T012 [US2] In `crates/coris_ui/src/keymap_view.rs`, add recording (R6, data-model.md Recording):
  - pressing `keymap-keys-*` or `keymap-add-*` starts recording, and the row turns `elevated` with the recording box and "Recording" as its Source;
  - the interceptor takes key-downs, ignores lone modifiers, and Escape cancels;
  - the first combination waits one second for a second step;
  - the result goes to `set_binding`, `write_keymap` and `apply_keymap`, and sets `written`.
- [X] T013 [US2] In `crates/coris_ui/src/keymap_view.rs`, render the conflict marker "▲ Also “<label>”" and the Reset chip on User rows. Reset goes through `reset`, `write_keymap` and `apply_keymap`. Recording an action's own default keys leaves no entry.
- [X] T014 [US2] Window tests:
  - recording Ctrl Shift Y on Show all commands makes it User and the file holds one entry;
  - recording the keys of another global action shows the marker on both rows, and Conflicts counts 2;
  - Escape while recording changes nothing;
  - a chord (Ctrl K, then S, the clock advanced less than 1 s between them) is saved as `ctrl-k s`;
  - a single combination is saved after the clock passes 1 s;
  - Reset restores the default and the file holds `[]`;
  - "+ Add" on New session records keys that then open the New session dialog;
  - recording Ctrl K does not open the palette.

**Checkpoint**: US2 acceptance scenarios 1–5 pass.

---

## Phase 5: User Story 3, the keymap is real (P2)

**Goal**: changes are saved and obeyed, and the file can be edited by hand.

**Independent test**: SC-004 and the steps of quickstart.md.

- [X] T015 [US3] In `crates/coris_ui/src/lib.rs` and `keymap_view.rs`:
  - the status bar reads "Saved to ~/.config/coris/keymap.json" while Keymap is the current section and `written` is set; otherwise it keeps `007`'s line (R11);
  - "Open keymap.json" creates the file with `[]` when it is missing and opens it in an editor tab;
  - saving that tab reloads and applies it through the watcher (US3.4).
- [X] T016 [US3] Window tests:
  - a recorded binding runs its action at once (SC-004);
  - the status bar names `keymap.json`;
  - a hand-written `keymap.json` change on disk is applied and shown in the table;
  - an unknown action shows "Skipped entry N: unknown action …";
  - an equally specific User binding wins over the Default one on the same keys (FR-011);
  - "Open keymap.json" opens a tab on the file.

**Checkpoint**: US3 acceptance scenarios 1–6 pass.

---

## Phase 6: Polish

- [X] T017 [P] Add a `keymap` mode to `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`. It writes a `keymap.json` that gives one change and one conflict, then shows the Keymap page with one row recording. Compare with the design at 1440×900 (SC-002).
- [X] T018 [P] Update `docs/ARCHITECTURE.md`:
  - a "Keymap" section (`keymap.json`, the base snapshot, applying, recording);
  - the `coris_settings` row of the crates table;
  - the M7 row ("keymap **done**, `017-settings-keymap`").
- [X] T019 Fill in the Deviations table of `specs/017-settings-keymap/spec.md` from the code and the shot (for example the When phrases, skipped entries under the toolbar, and the design's status bar saying "boron"), set the Status line, and record the design commit.
- [X] T020 Run the quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

---

## Dependencies

- T001 → T002 → T003. T004 is independent.
- T005, T006 and T007 depend on Phase 1. T008 depends on T006 and T007.
- US1 (T009–T011) depends on Phase 2. US2 (T012–T014) depends on T009. US3 (T015–T016) depends on T012.
- Polish comes last.

## Parallel examples

- T004 runs alongside T001–T003.
- T005 runs alongside T006.
- T017 runs alongside T018.

## Implementation strategy

MVP is Phases 1–3: the real keymap, read-only, with search and filters. Phases 4 and 5 add changing bindings and saving them.
