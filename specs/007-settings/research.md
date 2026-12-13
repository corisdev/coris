# Research: Settings screen

Decisions taken while planning `007-settings`. The spec's clarifications (2026-12-13) already settle the format (JSON with comments), the leftover TOML files (ignored) and the placeholder pages; these notes settle how.

## R1. JSONC crate

**Decision**: `jsonc-parser` 0.34 (dprint) with features `cst` and `serde`, pinned in `[workspace.dependencies]` and used only by `coris_settings`.

- `jsonc_parser::parse_to_serde_value::<serde_json::Value>(text, &ParseOptions::default())` reads a file with `//` and `/* */` comments and trailing commas into the `serde_json::Value` the layers hold. The default options allow both.
- Its `ParseError` gives `line_display()` and `column_display()` (1-based), which fill `LayerError { line, column }` (US4/AC4).
- `cst::CstRootNode::parse` builds a syntax tree that keeps every comment and whitespace token; `object_value_or_set`, `CstObject::get`, `object_value_or_set(name)`, `append` and `CstObjectProp::set_value` change one key, and `to_string()` gives the file back with the rest untouched (R2).

**Rationale**: one crate both reads and edits JSONC; it is the parser behind dprint and Deno's config handling, MIT, with no required dependency beyond `serde` (already in the tree).

**Alternatives considered**:
- `json_comments` (strip comments, then `serde_json`): reads, but cannot write without losing comments, and does not accept trailing commas.
- `json5`: a different, broader format (unquoted keys, single quotes) that Zed and VS Code do not write; no editing that keeps comments.
- Editing text by hand around `serde_json` spans: fragile and more code than the crate.

## R2. Writing one key

**Decision**: `SettingsStore::write(scope, key, serde_json::Value)` parses the existing user or folder file into the CST (an empty or missing file starts from `{}`), walks the dotted key through `object_value_or_set(part)` for each parent, then sets the leaf: `set_value` when the property exists, `append` otherwise. The new text is written with the existing `write_atomic`. A `serde_json::Value` is turned into the crate's `CstInputValue` by a small recursive function in `write.rs`.

- A file that does not parse is not written; the error names the file (US4/AC4: "the file is not overwritten").
- A parent that exists but is not an object (for example `"files": 3`) is an error, not replaced.
- The workspace layer keeps today's `edit_json` on the workspace file through `serde_json` (R3).
- New files are written with two-space indentation, which the CST uses for appended properties.

**Rationale**: keeps comments, key order and indentation as FR-012 requires, with the same shape as today's `edit_toml`.

## R3. The workspace file stays strict JSON

**Decision**: the `.coris-workspace` file is read and written as it is today, with `serde_json` (no comments), by `coris_workspace` and by `edit_json`.

**Rationale**: Coris itself rewrites this file (folders, names) through `coris_workspace::Workspace`, which would drop comments anyway; it is a project file, not a settings file. FR-008 names it only as the source of the workspace layer. Making it JSONC is a separate change if ever wanted.

## R4. Opening Settings

**Decision**: an action `settings_view::OpenSettings`, bound to `cmd-,` on macOS and `ctrl-,` elsewhere (the same `cfg!(target_os = "macos")` choice as `editing::SAVE_KEY`), with no key context so it works from the editor, the composer and the terminal. The title bar's gear button dispatches it. It selects `CenterTab::Settings`; the tab appears in the center tab bar after Graph, closable like the Graph tab.

**Rationale**: matches the convention for `008` and `017` ("Ctrl is ⌘ on macOS"). `ctrl-,` sends nothing meaningful to a terminal on Linux, so binding it outside the terminal's context is safe (unlike `ctrl-\` in `011`).

## R5. Sections and placeholder pages

**Decision**: `SettingsSection { General, Agents, Permissions, Appearance, Keymap }`, held in the Shell, default `Agents` (the only page with content). Selecting Agents shows the Agents section; any other entry replaces the content with its heading and "Not available yet" in `muted`. The section is not saved in the layout.

**Rationale**: the spec's clarification (Q5); the Agents page has a single section, so "bring into view" is showing it. Not saving the section keeps the layout format unchanged.

## R6. The agents table's data

**Decision**: rows come from `AgentSessions::registry.entries()` (`coris_agent::AgentEntry`), which already holds the built-in agents and the user's `agents` entries with their found state from file checks. Columns: name (`definition` name), chat command (the resolved ACP program and arguments, or the configured command when not found), CLI command (`cli()` file name, or "—"), state from `is_found()`. When an agent has no chat command the cell reads "—". Every command is passed through `coris_agent::redact(line, &env_values)` before it is shown, so a token in its arguments never reaches the screen (FR-011). Edit and "+ Add agent" render with no handler (FR-005). A cell too long for its width is cut with an ellipsis and carries a tooltip with the full (redacted) command; its `aria_label` holds the same text, which is what the window tests read.

**Rationale**: no new data, no process started (SC-005); the registry is rebuilt when the user settings change, so the table follows US4/AC5.

## R7. "Saved to <file>"

**Decision**: `SettingsStore` records the path of its last successful `write` (`last_written()`). While Settings is active the status bar's right side reads "Saved to <path>", with the home directory shown as `~`, once something was written in this session, and is empty before that.

**Rationale**: the status bar shows where *the last change* was saved; this feature has no control that writes, so the slot stays empty until `014`–`017` add them, but the data and its test exist now. A read-only file makes `write` fail with `SettingsError::Io`, nothing changes, and `last_written` keeps its old value (edge case "read-only settings file").
