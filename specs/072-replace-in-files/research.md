# Research: Replace in Files (072)

Each entry: the decision, why, and what else was weighed.

## R0. What happens today

- `coris_project::search` reports, per file, `LineMatch { line, column, text, ranges }`. A line over
  240 bytes is cut around its first match, and matches past the cut are dropped, so the counts are too
  low there.
- `Matcher::replacement(text, range, with, preserve_case)` exists and follows User Story 4; the find
  bar uses it.
- The Search panel draws the Replace field, Preserve Case, Replace All, and Replace and Dismiss on the
  selected match, all faded. Only a match can be selected, and the list takes no focus.
- `write_text` writes a temporary file, syncs it and renames it over the old one. It gives every line
  the dominant ending, so it changes a file with mixed endings.
- `Editors::reload` of an unchanged tab sets the text anew and loses its undo history.
- `menu::ReplaceInFiles` is declared with no handler, which disables the menu item.

## R1. What a listed line must remember

**Decision.** `LineMatch` gains `mark` (a `SavedMark`, length and hash, of the whole line without its
line ending) and `count`, the number of matches on the line that are in the list. All counts use
`count`. When the limit of 10,000 falls inside a line, `count` is what still fitted, and only the first
`count` matches of the line are replaced.

**Why.** FR-006 needs to know a changed line, also past the cut, without holding every long line.
`SavedMark` already does this for whole files.

**Alternatives.** Keeping the whole line: a minified file can be one line of 5 MiB. Going by the
file's modified time: one edit elsewhere in the file would skip all its matches.

**Also.** The search reads the byte order mark as part of line 1, so `^word` misses there while the
editor finds it. `search_file` drops it first; the replacement does the same, so both read one text.

## R2. Replace in the bytes of the file, line by line

**Decision.** `replace::apply` walks the raw text split at `\n`, without a trailing `\r`, exactly as
`Matcher::lines` does. For each listed line whose mark fits, it runs the matcher on that line and
replaces the first `count` matches from the ranges found before any change. Nothing else is touched. A
`\n` in the replacement becomes the dominant ending of the file, as `normalize` tells it.

**Why.** SC-002 asks that only the bytes of the matches change, with mixed endings too. Reading with
`read_text` and writing with `write_text` cannot promise that.

**The same function serves tabs**: an editor's text is that text with `\n` only and no mark.

**Lines are found by number, not searched for.** A line that moved counts as changed and is skipped, as
the spec's Assumptions say.

## R3. Writing: by rename, without a sync per file

**Decision.** `doc.rs` splits `write_text` into making the bytes and writing them. The write takes
whether to sync. The editor's save keeps syncing, and so does a replacement in a file open in a tab, as
those are few. Files without a tab are not synced.

**Measured** on the development Mac, 1,000 files of 8 KB, read, replace, write and rename:

| | 1 thread | 4 threads | 8 threads |
|---|---|---|---|
| with `sync_all` | 4.07 s | 3.49 s | 3.22 s |
| without | 0.14 s | – | 0.07 s |

**Why.** With a sync per file SC-004 (3 s) cannot be met, whatever the number of threads. The rename
keeps FR-007: a reader, a crash of Coris or a closed window sees the old file or the new one. What is
given up is a power cut in the seconds after. One thread is enough, which also keeps Cancel and the
order of files simple.

**Before writing**, `replace_file` refuses:

- a path that is not a regular file, or whose real place is not the folder's real root plus the listed
  path: a directory may have become a symbolic link since the search;
- a file over 5 MiB, binary or not valid UTF-8 (FR-009), and a read-only one, as `write_text` does;
- a file whose modified time or size changed between its reading and the rename. This narrows the race
  with an agent to the rename itself; no portable way closes it.

**Measured after building** (release, the same Mac, 2026-12-23), 10,000 matches in 1,000 files of 8 KB:

| | Time |
|---|---|
| the core alone, one thread | 0.17 s |
| the background task, local history on disk included | 0.21 s |
| `LocalHistory::record_all` for the same files, 64 at a time | 0.06 s |
| the longest turn of the UI thread, a frame included | 12.7 ms (8 to 13 ms over two runs) |

The longest turns are those of files open in a tab, which are written with a sync. Taking in a batch of
about 280 files took 2.6 ms. The tests are `ten_thousand_matches_in_a_thousand_files_are_fast` and
`the_interface_stays_free_during_a_large_replacement`, both ignored by default.

## R4. Files open in a tab

**Decision.** Files with a tab are handled on the UI thread, one per turn of the event loop, before the
rest:

- **no unsaved edits**: `Editors::check` first, so the tab equals the disk; then replace in the raw
  text, write it, note the new disk version and saved mark on every tab of the file, and change the
  text of the tab as one undo step with cursors and scroll kept;
- **unsaved edits**: `apply` on the tab's text, changed as one undo step; the disk is not touched.
  Auto save then acts by its own rule (FR-008);
- **an input method is composing in it**: the file is left alone and named with that reason.

The change goes through `apply_edit`, which gives one undo step and brings the other tabs of the file
along. `own_text` is not set, so the shell takes it as the user's edit, not an agent's. The agent's
lines are found by comparing texts, so a replaced line is no longer the agent's by itself.

**Why on the UI thread.** Between a write in the background and the change of the tab, the user could
type, or the watcher could reload the tab and drop its undo history. Open files are few, and one
costs well under a millisecond of disk work.

**Alternative.** `Editors::save` after the change: it would even out mixed line endings (R0).

## R5. Running over many files

**Decision.** `Shell` (new `replacing.rs`) runs one replacement at a time. The panel hands it the
listed lines of the chosen rows, grouped by file, with the matcher, new text and Preserve Case. Files
without a tab go to one background task that checks a cancel flag between files and adds each result to
a shared list; the UI takes batches every 50 ms, as the search does.

- **A file opened meanwhile** is taken off the queue. The background task holds the queue's lock while it
  writes a file; when a tab opens, the shell takes the lock, so it waits for one file at most. Still
  queued: the file is removed and replaced through its tab (R4). Already written: `Editors::check` brings
  the new text into the tab. Both happen in the turn that opened the tab, before the user can type.
- After one second the summary line reads "Replacing… 340 of 1,000 files" with Cancel.
- While it runs, Replace All and Replace are disabled. A new search is allowed; results of the
  replacement then no longer touch the list (the panel's generation tells).
- Dropping the shell sets the flag, so closing the window stops after the file being written.
- For each file the result says, per listed line, whether it was replaced, had changed, or stayed the
  same, and how many lines it added. Replaced rows leave; the rows left in that file move down by the
  lines added above them.
- After a replacement of a cut list (10,000), the search runs again.

## R6. Undo

**Decision.** For each file the record keeps the pieces replaced (where, how long the new text is, the
old text) and a `SavedMark` of the text as it was left. Undo reads the file, compares the mark, and
puts the pieces back; the result is byte for byte the file before. The record is one per window, on the
shell, replaced when a later change actually changed something, and dropped with the workspace.

| At Undo, the file | What happens |
|---|---|
| has no tab, disk as left | written back |
| has a tab without unsaved edits, disk as left | written back, and the tab changed in one undo step |
| was replaced in an unsaved tab, tab text as left | the tab gets its text back and stays unsaved if it still differs from the disk |
| anything else, also a tab since closed or edited | left alone and named |

Undo runs through the same runner as a replacement (R5): tabs first, the rest in the background, with
progress and Cancel. Files it did not reach stay in the record.

**The message has a key**, so a new one takes the place of the last. Otherwise its Undo, still on screen,
would undo the newer replacement (US3.3).

**Why pieces.** 10,000 matches may lie in 10,000 files of up to 5 MiB; copies would not fit in memory,
and FR-013 allows no limit on size. Pieces are bounded by the text that matched.

**Alternative.** Local history: it stops at 1 MiB per file and drops old saves (spec, Assumptions).

**For `075`.** Its changes are also ranges with new text, so its record has the same form. This feature
adds nothing for it beyond keeping the record outside the Search panel.

## R7. The preview

**Decision.** `Matcher::preview(line, i, with, preserve_case)` gives the new text of the i-th shown
match. For a line that was not cut it runs `replacement` on the line. For a cut line the search stores,
for each shown match, its groups' text, since anchors and word edges read differently in a cut line. A
match of over 1 KiB on a cut line stores nothing: its row shows "…" as the new text and says "Too long
to preview".

**Why.** In this regex engine a group never reaches outside its match, so storing groups costs no more
than the matches shown. Without the bound, `.*` over minified files would hold every line whole.
This is the one case where the row does not show the exact text (FR-003); the spec names it.

**Drawing.** Only visible rows build a preview, so typing in the field costs one frame and no search
(FR-002). A line break in the new text is drawn as "↵". The row's indent is dropped only up to its
first match, so a match in the indent is shown too.

## R8. Local history of many files

**Decision.** `LocalHistory::record_all(saves, at)` records a batch in one transaction and prunes once.
The runner calls it from the background with batches of 64 files.

**Why.** `record` prunes each time, which sums the size of the whole store; 1,000 times that would also
hold the lock the Timeline needs. `timeline_saved` starts one task per file, which is right for one save.

## R9. Selection and keys in the list

**Decision.** The panel's selection becomes a row of any kind, as in the References list, and the list
gets a focus handle and its keys: ↑ ↓ move, ← → fold, Enter opens a match or folds. F4 still steps
through matches. Replace and Dismiss are actions with key contexts, not raw key presses, so Settings ›
Keymap can show and change them: `SearchPanel` for the whole view, `SearchList` for the list. Dismiss is
bound in the list only, so ⌘ ⌫ keeps deleting text in the fields.

**After Replace on a match**, the next match in list order is selected and shown, as F4 does.

**After Dismiss**, the row that takes its place is selected.

## R10. The list of results moves to the core

**Decision.** `coris_project::results::ResultList` takes over from the Search panel: folders, files and
matches, View as List or Tree, folding, the rows shown, F4's order, and now selection of any row,
Dismiss, the lines under a row, and what a replacement leaves. The panel keeps the fields, the running
search and the drawing. The move comes first and changes no behaviour.

**Why.** Constitution I wants views to draw state that a core crate owns. This feature adds the most
delicate logic of the list: which matches a press may touch, and where the others are afterwards. In the
core it is tested without a window. `ReferenceList` is the model.

**Alternative.** Leaving the list in the panel: less to move, but against the constitution.

## R11. Files that failed

**Decision.** The message names three. With more, the summary line of the Search view shows "7 files not
replaced", a link to a dialog that lists every file with its reason. It stays until the next replacement
or Undo, also when a search runs.

**Why.** A message holds one action, which is Undo, and leaves after five seconds. FR-011 asks for every
reason.
