# Research: Find in Folder and Find in workspace like VS Code

## R1 — Glob matching: which engine

- **Decision**: Build each folder's include and exclude sets with `ignore::gitignore::GitignoreBuilder` (already a dependency of `coris_project` through `ignore`, and already used by `ignore_rules.rs`). Each comma-separated item is translated to one gitignore line (R2) and matched with `matched_path_or_any_parents`, so a pattern that names a folder matches everything under it.
- **Rationale**: No new dependency (constitution VI). Gitignore semantics already give: `*` stays inside one segment, `**` crosses segments, `?`, `[…]`, `{a,b}` (globset alternates), backslash escapes, and "a pattern without `/` matches at any depth". Parse errors (unclosed `[` or `{`) come back from `add_line`, which gives FR-004 its message.
- **Alternatives considered**: `globset` directly — the same engine one level down, but a new direct dependency and we would rebuild "match any parent" by hand. `ignore::overrides::OverrideBuilder` — whitelist semantics (an include set turns everything else into "ignored"), which mixes badly with excludes and the ignore-files toggle.

## R2 — Translating VS Code patterns to gitignore lines

VS Code's rules (search view): a pattern not starting with `./` matches at any depth; `./` anchors at the folder; in a multi-root workspace `./<FolderName>/…` aims at one folder.

- **Decision**, per trimmed, non-empty item (split on commas outside `{…}`):
  1. Drop one trailing `/`.
  2. `./rest` → anchored. In a multi-folder workspace, if the first segment of `rest` equals a folder's name, the pattern belongs to that folder only and the segment is removed; an empty remainder means "the whole folder". The gitignore line is `/rest`.
  3. Otherwise, if the item contains `/` and does not start with `**/`, the line is `**/item` (gitignore would otherwise anchor a pattern with a middle slash); else the line is the item itself.
- **Rationale**: Matches US2-4 to US2-6 and keeps every rule a one-line translation tested in isolation.
- **Alternatives considered**: Matching folder names case-insensitively — rejected (spec: case-sensitive everywhere).

## R3 — Not walking what cannot match (FR-007, SC-004)

- **Decision**: The walk keeps starting at the folder root (so the root's `.gitignore` is still read with `parents(false)`) and prunes in `filter_entry`:
  - a directory matched by an exclude line is skipped (with its contents);
  - when every include line for the folder is anchored, a directory is walked only if it is an ancestor or a descendant of one of their literal prefixes (the segments before the first glob character). `./src/ui` therefore walks `src`, `src/ui` and below, and nothing else;
  - with "only open editors", a directory is walked only if it is an ancestor of an open file.
  Files are then checked against include, exclude and the open set before they are read.
- **Rationale**: Find in Folder on a subfolder walks only that subtree; excluded `target/` is never listed.
- **Alternatives considered**: Starting the walk at the subfolder — loses the ignore files of its parents unless `parents(true)`, which would read ignore files above the workspace folder.

## R4 — "Find in Folder…" text

- **Decision**: `coris_project::search::folder_include(folder: Option<&str>, rel: &Path) -> String`: escape `*?[]{},\` in every segment with a backslash, join with `/`, prefix `./`. `folder` is `Some(name)` only in a multi-folder workspace. Root of a one-folder workspace → empty string.
- **Rationale**: Pure, testable without a window (constitution I, II). The name is the unique name the search already shows (`git_panel::unique_names`), so two folders with the same base name stay distinct.

## R5 — Seeding the query

- **Decision**: `coris_project::search::seed(text: &str, selection: Range<usize>, regex: bool) -> Option<String>`: a non-empty selection on one line (no `\n`) and at most 1,000 characters is the seed; an empty selection takes the word around it (letters, digits, `_`), none if the cursor is not on or next to a word; with `regex`, the seed is `regex::escape`d. The shell reads the active file editor's value and `selected_range()` only when that editor has focus.
- **Rationale**: `coris_ui` has no `regex` dependency; the rule is text logic and belongs in a core crate with unit tests. `lsp.rs` keeps its own `word_at`; merging them is an unrelated refactor (CLAUDE.md, surgical changes).

## R6 — Open editors and the ignore toggle in the UI

- **Decision**: `SearchPanel` receives a weak handle to the shell's `Editors` and reads the open documents' paths when a search starts. "Use Exclude Settings and Ignore Files" is a panel flag, on by default; the walk hides ignored files when `flag && folder.hide_ignored`.
- **Rationale**: No new event between shell and panel; the list is read once per run (spec: opening tabs does not re-run).

## R7 — The folder scope menu

- **Decision**: Remove `scope`, `menu_open`, `set_scope`, `render_menu`, `menu_top` and the scope test from `search.rs`; `Shell::find_in_folder` sets the include text instead. The existing test is replaced by an include-pattern test with two folders.
- **Rationale**: FR-009; `010` kept the menu only until the include field worked.
