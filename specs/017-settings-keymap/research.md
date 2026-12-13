# Research: Settings, Keymap page

Decisions for `017-settings-keymap`, clarified on 2026-12-13. Each entry gives the decision, why, and what was rejected.

## R1. Part A and Part B are built together

- **Decision**: build User Stories 1–3 in one pass on the real keymap. No sample bindings are added to `sample.rs`. Window tests use a temporary user folder, and its `keymap.json` produces the changed, conflicting and unset states the design shows.
- **Rationale**: the pieces Part B was waiting for all exist now. `coris_settings` owns the user files, the editor opens files in tabs, and the window's bindings are real GPUI bindings. Sample data would be a second, throwaway table, so the parts are built together as in `008` R1.
- **Alternatives**: building Part A on sample data first. Rejected: the work would be done twice and nothing would be learned from it.

## R2. Where the logic lives

- **Decision**: a new module `coris_settings::keymap`, without GPUI, holds:
  - the file format (read with the same JSONC parser as `settings.json`; written atomically);
  - resolving the defaults with the user's entries into rows that carry a source;
  - conflicts, the Changed and Conflicts filters, and search by name or by keys;
  - the user entries to write after a change;
  - key-cap labels per platform.

  `coris_ui` has a new module, `keymap_view.rs`, that holds:
  - the action catalogue (GPUI action name, label, group), which needs GPUI actions;
  - reading the defaults from the window's keymap and applying the user's entries to GPUI;
  - recording;
  - the page itself.
- **Rationale**: constitution I. The spec places the keymap file with the other user settings in `coris_settings`. The catalogue follows the pattern of the palette's `COMMANDS` table (`008` R2).
- **Alternatives**:
  - `coris_workspace`, next to the palette: rejected, because the file is a user setting.
  - A new crate: rejected by constitution VI.

## R3. The file format of `keymap.json`

- **Decision**: a JSON array of entries. Comments and trailing commas are allowed, as in `settings.json`:

  ```json
  [
    { "keys": "ctrl-shift-p", "action": "palette::TogglePalette" },
    { "keys": "ctrl-k s", "action": "editor::Save", "when": "Shell" }
  ]
  ```

  - `keys` uses GPUI's keystroke syntax: modifiers joined by `-`, and steps of a chord separated by a space.
  - `action` is the GPUI action name (`namespace::Name`, as Zed writes it).
  - `when` is a GPUI key context; leaving it out means everywhere.
  - An entry for an action replaces that action's Default binding.
  - Only User bindings are written: recorded or added keys that differ from the default. A Reset removes the action's entry. Recording an action's default keys also removes its entry (spec edge case).
- **Rationale**: FR-009 asks for "only the user's differences". One entry per action matches the page: one binding per row, and recording replaces it. GPUI action names are already unique and can be built by name (`App::build_action`), so a second set of ids is not needed.
- **Alternatives**:
  - Zed's `{ "context": …, "bindings": { keys: action } }` groups: rejected, because one action per entry is simpler to diff and to reset.
  - VS Code's `-command` removals: rejected, because nothing in this feature removes a binding without replacing it.

## R4. Reading the defaults and applying user bindings

- **Decision**:
  - After every module's `init` has bound its keys, `keymap_view` takes a snapshot of the window keymap (`cx.key_bindings().borrow().bindings()`, `KeyBinding: Clone`). The snapshot is kept in a GPUI global and is the **base keymap**, "VS Code".
  - A catalogue action's Default binding is the last binding of that action name in the base that is not `NoAction`. Its keys come from `KeybindingKeystroke::inner().unparse()`, joined by a space; its When comes from the `Display` of its context predicate.
  - Applying the keymap runs `cx.clear_key_bindings()`, then re-adds every base binding except those of actions the user rebinds, then adds the user's bindings in file order with `KeyBinding::load(keys, cx.build_action(action, None)?, predicate, …)`. Applying runs at start, after each change on the page, and when `keymap.json` changes on disk.
- **Rationale**: the table shows exactly what the window binds, with no second copy of the defaults to keep in step (FR-008). Clearing and re-adding is the only way GPUI removes a binding. It keeps `gpui-component`'s own input bindings because they are part of the snapshot. Adding user bindings last gives them GPUI's precedence for equally specific bindings, which is the rule of Clarification Q3 (FR-011).
- **Alternatives**:
  - Binding `NoAction` over replaced defaults without clearing: rejected, because Reset could not bring a default back.
  - Moving every module's defaults into one table: rejected as a refactor of ten modules for no behaviour change.

## R5. Conflicts

- **Decision**: two rows conflict when their keys are equal and their When contexts overlap. Contexts overlap when either is empty or `Shell` (the window's root context, active wherever focus is), or when they are the same text. The page lists both rows under Conflicts and marks each row with the other action's name (FR-004). Which one runs is GPUI's rule (R4).
- **Rationale**: Coris's contexts are single names (`Shell`, `Terminal`, `GitPanel`, `GitGraph`, `InteractiveRebase`, `Composer > Input`), and every one sits inside `Shell`. An empty or root context, or equal text, covers every overlap that occurs among the catalogue's bindings.
- **Alternatives**: evaluating the predicates against every possible context stack. Rejected as overreach for the contexts Coris has.

## R6. Recording

- **Decision**:
  - Pressing a binding, or "+ Add", sets `Recording { action, first: None }`. While the page records, a keystroke interceptor (`cx.intercept_keystrokes`) runs before GPUI matches bindings: it takes each key-down and stops it from propagating.
  - Pressing Escape cancels. A modifier key on its own is ignored.
  - The first combination is held for one second, GPUI's chord timeout. A second combination within that second makes a two-step chord. When the second ends without one, the single combination is the binding.
  - The binding is saved through R3 and applied through R4.
- **Rationale**: the interceptor runs before bindings match, so recording Ctrl K does not open the palette. FR-003 asks for one combination or a two-step chord, and the design has no confirm button. The one-second wait is the same rule GPUI uses to tell a chord's first step from a single key.
- **Alternatives**: confirming with Enter. Rejected: the design does not show it, and Enter itself could not then be recorded.

## R7. Search by keys

- **Decision**: while the search field has focus, a key-down with Ctrl, Alt or ⌘ (the platform's command key) sets a key query instead of text, and the field shows the keys as caps. Plain typing searches by name (spec Assumption). A key query keeps the rows whose keys start with the pressed combination, so pressing Ctrl K also finds "Ctrl K then S". Typing text clears the key query.
- **Rationale**: US1.6. On macOS the stored keys already say `cmd`, so pressing ⌘K matches what the table shows as ⌘ K (spec edge case).

## R8. Key-cap labels

- **Decision**: `key_caps(keys, mac)` returns one list of caps per chord step.
  - On Linux the modifiers read Ctrl, Alt, Shift and Super.
  - On macOS they read ⌘ for `cmd`, ⌃ for `ctrl`, ⌥ for `alt` and ⇧ for `shift`.
  - Keys are capitalised (`k` → K, `enter` → Enter, `backspace` → Backspace, `` ` `` stays).
  - The view draws "then" between steps.
- **Rationale**: FR-005. Labels are pure string work and are tested in the core crate.

## R9. The three new actions

- **Decision**:
  - `shell::ToggleSessionsSidebar` (Ctrl B / ⌘B) and `shell::ToggleRightSidebar` (Ctrl Alt B / ⌘⌥B) hide and show the sessions sidebar and the right sidebar. The state lasts for the window's life. While the Chat tab is split, the right-sidebar toggle flips the split's own sidebar flag instead (`011`).
  - `palette::GoToFile` (Ctrl P / ⌘P) opens the palette listing files only, in a new `Scope::Files` that keeps the FILES group.
  - `agent::NewSession` has no default keys. It opens the New session dialog and is the "Not set" row of SESSIONS AND AGENTS.
  - On Linux, `ctrl-b`, `ctrl-alt-b` and `ctrl-p` join `terminals::KEYS_FOR_PROGRAMS`, so programs in the terminal still receive them (`020` R13).
- **Rationale**: Clarification Q4. Each action calls state that already exists, or one boolean.
- **Alternatives**: saving the sidebar state in the layout. Rejected, because nothing asked for it.

## R10. Which actions are listed

- **Decision**: the catalogue is a static table in `keymap_view.rs`:

  | Group | Actions |
  |---|---|
  | GENERAL | Open command palette, Show all commands, Open settings, Toggle sessions sidebar, Toggle right sidebar, Split right |
  | SESSIONS AND AGENTS | New session, Next mode, Keep agent change, Reject agent change |
  | FILES AND SEARCH | Go to file, Find in workspace, Next match, Previous match |
  | GIT | Show Git Graph, Find in graph, Commit staged changes |
  | EDITOR | Save, Close tab |
  | TERMINAL | Show terminal, New terminal, Copy, Paste, Scroll page up, Scroll page down, Scroll to top, Scroll to bottom |

  The composer menu's up, down, enter, tab and escape are left out, and so are the `NoAction` bindings that pass keys to the terminal. A window test checks that every catalogue name builds an action (`cx.build_action`). A unit test checks that every catalogue action has a binding in the base, except those meant to be "Not set".
- **Rationale**: Clarification Q5.

## R11. Saving and the status bar

- **Decision**:
  - `keymap.json` sits next to the user `settings.json` (`~/.config/coris/keymap.json`).
  - After each change the page writes the file atomically (the `write_atomic` of `coris_settings`), applies it, and records the path. While Keymap is the current section and the keymap has been written in this window, the status bar reads "Saved to ~/.config/coris/keymap.json"; otherwise it keeps `007`'s settings line.
  - The file's folder is watched like the settings files. A change on disk reloads the file and applies it again (US3.4). Entries skipped because of an unknown action, unreadable keys or a bad shape are listed under the toolbar as one muted line each: "Skipped entry N: <reason>". The design does not draw this, so it is a deviation.
- **Rationale**: FR-009 and US3.2, US3.4, US3.6. Reusing the settings watcher and the atomic write adds no new machinery.

## R12. Testing

- **Decision**:
  - `coris_settings::keymap` unit tests: parse (comments, bad entries skipped with reasons), write and read back, resolve (Default, User, Not set), conflicts and overlap, the Changed and Conflicts counts, search by name and by keys (prefix for chords), the entries after record, add, reset and recording the default keys, and key caps on both platforms.
  - `coris_ui` window tests:
    - the page's parts and sizes;
    - search by name and by keys;
    - each filter;
    - recording a combination, a chord (the clock advanced past one second) and Escape;
    - the conflict warning;
    - Reset;
    - "+ Add" on New session;
    - a recorded binding working at once and `keymap.json` holding only it;
    - a hand edit of `keymap.json` applied;
    - a skipped entry shown;
    - the three new actions;
    - the Linux terminal keys.
- **Rationale**: constitution II and SC-003, SC-004.
