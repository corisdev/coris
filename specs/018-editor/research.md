# Research: Editor

## R1: Which editor widget

**Decision**: `gpui_kit::component::input::{Editor, EditorState}` (`InputBaseState<EditorMode>`), one `Entity<EditorState>` per open document, built with `EditorState::new(window, cx).language(name).default_value(text)`, line numbers on, soft wrap off.

**Rationale**: ARCHITECTURE already fixes the rope and tree-sitter of `gpui-component`. It gives undo/redo, selection, gutter and highlighting with no code of ours. `InputEvent::Change`, `Focus` and `Blur` are the hooks for dirty tracking and auto save; `set_value` replaces text while keeping undo history, which suits reload; `cursor_position` and `set_cursor_position` carry the saved line.

**Alternatives**: our own text view (months of work, rejected); `Textarea` (no gutter or highlighting).

## R2: Grammars

**Decision**: enable the grammar features listed in plan.md on the `gpui-kit` dependency. The plain `tree-sitter` feature only brings JSON. Unknown extensions fall back to `text`.

**Rationale**: `tree-sitter-languages` (all grammars) would build dozens of C parsers; the chosen set covers the languages Coris's own users work in. Adding one later is a one-word change. Measured in T001: `cargo check -p coris_ui` with the 13 grammars finished in about 16 s on top of a warm cache; a clean build was not timed.

**Alternatives**: all grammars (build cost); syntect backend (not the architecture's choice).

## R3: Text normalisation

**Decision**: the buffer holds LF only. `read_text` strips the BOM and converts CRLF to LF, recording `TextFormat { bom, eol, final_newline }`; `write_text` puts them back (mixed endings: dominant one, tie LF).

**Rationale**: one rule in the editor and in search later; the rope never sees `\r`. The byte round trip is tested for LF, CRLF, BOM, no final newline.

**Alternatives**: keep `\r\n` in the buffer (cursor and column bugs); refuse CRLF files (unacceptable).

## R4: Dirty tracking

**Decision**: `SavedMark { len, hash }` of the text at load or save. `is_modified(text)` is false when length and hash match. Undo to the saved state therefore clears the dot.

**Rationale**: no dependency on the editor's history internals. Hashing 1 MiB takes about 1 ms; it runs on `Change` events only when `len` equals the saved `len`.

**Alternatives**: a counter of edits (undo cannot return to clean); comparing full strings (allocates).

## R5: Telling our write from a foreign one

**Decision**: `DiskVersion { modified, len }` recorded at read and after each write. On `FsEvent::DirChanged(dir)` the UI asks `check_disk(path, &version)` for each open file in that dir: `Same` is ignored, `Changed` reloads or raises the notice, `Missing` raises "Deleted on disk".

**Rationale**: the watcher of `001` is per directory and coalesced; it has no path or cause. Comparing versions is cheap and cannot loop on our own write.

**Alternatives**: a per-path watcher (more handles, a change to `001`); content hash compare (reads the file for every event).

## R6: Atomic save

**Decision**: write to a hidden temp file in the same directory (`.<name>.coris-tmp`), copy permissions, `fsync`, rename over the target. Symlinks are resolved first so the link is kept and the target is replaced.

**Rationale**: no half-written file if the app or machine dies. Same-directory rename stays on one filesystem.

**Alternatives**: in-place `write` (truncates first; unsafe).

## R7: Save changes dialog and quit

**Decision**: add `dialog::save_changes` beside `destructive` and `failure` in `dialog.rs`, using the same `window.open_dialog` layer. Quit goes through `window.on_window_should_close`, which returns false while a dialog chain is pending.

**Rationale**: reuses the dialog look already built for `013-dialogs`.

## R8: What happens to the sample file view

**Decision**: remove it with its `highlight()` helper. `CenterTab::File` becomes `File(DocId)`. With no document open, no file tab shows. Tests of `003` that click `center-tab-file` open a temp file first.

**Rationale**: two file views would be confusing; the sample existed only to be replaced.

## R9: Settings keys

**Decision**: `[editor] auto_save = "off" | "after_delay" | "on_focus_change"` and `confirm_close_unsaved = true`, both writable at user, workspace and folder scope, and not user-only. `014-settings-general` will bind its controls to them.

**Rationale**: matches the three options and the switch in the design.

## R10: Findings from implementation

- `EditorState::set_value` clears undo and emits no `Change`, so a clean reload recomputes the saved mark itself; a reload over a changed buffer uses `replace_all`, which keeps undo.
- The headless test window does not deliver `Blur` when focus moves, so the focus-change test emits it by hand.
- `write_text` refuses a read-only target: an atomic rename would otherwise replace a file the user marked read-only.
- GPUI key bindings do not accept `secondary-`; Save and Close are bound per platform (`cmd` on macOS, `ctrl` elsewhere).
