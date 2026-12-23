# Research: The editor's context menu

Read in the code at `cebedc2` and in `gpui-component` / `gpui-base` 0.13.0.

## R1. Which menu draws it

**Decision**: the hook `Editor::context_menu` stays the trigger. Its closure opens a `PopupMenu`
held by the shell, at the pointer, and returns the empty `NativeMenu`, which shows nothing.

**Rationale**:
- The hook hands out a `NativeMenu`. Its macOS and Linux versions show a label, an icon and a check
  mark, but no key, so FR-007 cannot be met with it.
- `PopupMenu` shows each action's current key, moves with the arrow keys, scrolls, and has
  submenus, which `078` needs for "Peek ›".
- A drawn menu can be tested in a window test; the system's cannot.
- The hook runs after the component moved the cursor (or kept the selection when the click was
  inside it), so FR-001 needs no code. It also runs with the editor's state released, so the shell
  can read it.
- `PopupMenu::action_context` takes the editor's focus handle: the focus goes back there and the
  action is dispatched from there, as if its key was pressed.

**Found while building**: the component's own rows look different and find keys by the first context
only, so each row is an element with its label and key. The key is looked up in the text's own
contexts, or Cut, Copy, Paste and Select All, which the editor binds, would show none.

**Alternatives considered**:
- Keep `NativeMenu` and drop the keys from the spec: loses what makes a menu teach its keys.
- Draw the rows as `tab_menu.rs`: no arrow keys, no submenus; the fallback if the look is wrong.
- The component's `ContextMenuExt` around the editor: it opens on its own mouse event, beside the
  editor's hook, so two menus would compete for one click.

## R2. Where the rules live

**Decision**: `coris_workspace::editor_menu::groups(&Place) -> Vec<Vec<Entry>>`. `Place` is plain
facts (booleans); an `Entry` has a label, the action's name and whether it is enabled. Empty groups
are not returned.

**Rationale**: a pure function covers hiding, disabling, order and separators in unit tests. The
action is a name built with `cx.build_action`, as the menu bar and the palette do. The items of
`075`, `077` and `078` are not in the code until they exist; the spec's table keeps their places.

**Alternatives considered**: a static table like `MENUS` with a condition per item: needs a function
pointer or an enum of conditions for each row, for 16 rows used once.

## R3. One name per command

**Decision**:
- Menu bar: "Go to References" becomes "Find All References". The palette takes its names from there.
- `menu.rs` gets a short list `OTHER_NAMES` (action, name) that `palette_entries` adds to the
  aliases it already has: "Go to References", "Change All Occurrences", "Toggle File Blame".
- `keymap_view::CATALOGUE`: title case for all rows. Search there already ignores case (checked by
  a test, US2.3).
- The commands without a place in the menu bar go to the palette's `COMMANDS`.
- Action names stay, also `menu::GoToReferences`, since `keymap.json` stores them (FR-013).

A test goes through the menu's entries and compares each with the menu bar, the palette and the
catalogue, allowing only the differences of FR-009.

**Alternatives considered**: one table that all four places read. It would touch every command of
the app and join two crates' tables for the sake of a dozen names; a test gives the same guarantee.

## R4. Type definitions and implementations

**Decision**: `Registry::type_definition` and `Registry::implementation`, both through the existing
`locations_request`; the answer has the same three forms as a definition's. The client announces
`linkSupport` for both. `Registry::offers(path)` returns which of the four requests a running
server for the file answers.

**Rationale**: the existing code already handles versions, timeouts, files outside the folders and
reading lines. The capability is a boolean or options, and `false` means no, so `offers` and the two
new requests read the value.

**When nothing is offered**: today a missing server and an empty answer both say "No definition
found for X". When a server runs for the file but does not offer the request, the notice says "The
language server does not offer this" (US3.6). With no server running, today's notice stays.

## R5. Going, listing, asking again

**Decision**: `AskedKind` gets `TypeDefinitions` and `Implementations`, and a method for its words
("Implementations of", "Implementation 2 of 5"), which four matches in the UI spell out today. The
`again: bool` of `lsp_ask` and `lsp_show_locations` becomes an enum: `Go` (one place opens, several
are listed), `List` (always listed), `Again` (listed, from the References tab, which keeps the keys).

**Rationale**: Go to Implementations and Find All Implementations ask the same question and differ
only in what is done with one result, so the difference belongs to the call and not to the kind.
References use `List`. Asking again and F4 work from `Asked` and need no change.

## R6. Code into the message box

**Decision**: the body of `send_problem_to_agent` becomes `mention_in_chat(path, lines, tail)`,
`lines` being absent for a whole file. It serves the problem's button and the three new commands.
`append_range_mention` takes the same optional lines and makes a `File` mention without them.

- Lines come from `Editors::selected_lines`, which already leaves out a line whose start only is
  selected.
- Explain adds " Explain this code." after the mention.
- The New session box holds text only, no mentions. "Send to agent" writes "@orders.rs:40" there
  today, a name without its folder, which an agent may not find. The shared function writes the path
  from the workspace folder instead, so this is also fixed for problems.
- Unsaved edits: a mention is read from disk when the message is sent. Not changed here.

**Alternatives considered**: putting the code itself in the message: larger, and out of date once
the file changes (FR-019).

## R7. Keys

**Decision**: `shift-alt-f12`, `ctrl-f12` / `cmd-f12` in the shell's context, `ctrl-f2` / `cmd-f2` in
the text's. None is bound today. GPUI shows the last binding of an action, so the new keys of a
command that has one already are bound before it.

**Note**: on macOS, function keys may need Fn; as with F12 today.

## R8. The Git group

**Decision**: shown when `Shell::blame_repo(doc)` finds a repository.

**Caution**: it resolves the file's real path, which touches the disk. FR-008 forbids that when the
menu opens, so the menu asks memory only: the file is in a repository when its blame was read
(`blame.docs` holds it), or when its path is under the root of a known repository.
