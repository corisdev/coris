# Contract: commands and texts (072)

## Actions

| Action | Label | Linux | macOS | Context | Enabled when |
|---|---|---|---|---|---|
| `menu::ReplaceInFiles` | Replace in Files | Ctrl Shift H | ⇧ ⌘ H | `Shell`, `Input` | Find in Files is |
| `search::ReplaceAll` | Replace All | Ctrl Alt Enter | ⌥ ⌘ Enter | `SearchPanel` | the Replace field is shown, the search ended with results, no replacement runs |
| `search::ReplaceSelected` | Replace the Selected Row | Ctrl Shift 1 | ⇧ ⌘ 1 | `SearchPanel` | the same, and a row is selected |
| `search::DismissSelected` | Dismiss the Selected Row | Delete | ⌘ ⌫ | `SearchList` | a row is selected |
| `search::UndoFilesChange` | Undo Last Change in Files | – | – | palette | there is an undo record and nothing runs |

- The digit keys are bound in both forms: `ctrl-shift-1` and `ctrl-!`, `cmd-shift-1` and `cmd-!`.
- `ctrl-shift-h` joins `KEYS_FOR_PROGRAMS`, so a focused terminal keeps it on Linux.
- All five are in `CATALOGUE` of the Keymap page; Undo Last Change in Files is in `COMMANDS` of the
  palette.

## Buttons

| Where | Buttons | When shown |
|---|---|---|
| Beside the Replace field | Replace All | always; faded while it cannot act |
| Match row | Replace, Dismiss | hover or selected; Replace only with the Replace field shown |
| File, directory, folder row | Replace All, Dismiss | the same |

Element ids: `search-replace`, `search-preserve-case` and `search-replace-all` stay. Row buttons are
`<row id>-replace` and `<row id>-dismiss`.

## Dialog (`013`)

| Case | Title | Buttons |
|---|---|---|
| With text | Replace 12 matches in 5 files with 'color'? | Replace, Cancel |
| Empty field | Delete 12 matches in 5 files? | Delete, Cancel |
| Cut list | Replace the first 10,000 matches in 812 files with 'color'? | the same |

Body: "Files open with unsaved edits are changed but not saved. You can undo this." The text in the
title is cut at 40 characters with "…". One match and one file read "1 match in 1 file".

## Message

The message has the key `files-change`: a new one, of a replacement or an Undo, takes the last one's place.

First line, with Undo as its action when something was replaced:

- "Replaced 12 matches in 5 files"; "Deleted 12 matches in 5 files" for an empty field
- "Nothing was replaced" when nothing was
- cancelled: "Replaced 340 matches in 120 files, then stopped"

Second line, parts joined by " · ", only those that apply:

- "1 file left unsaved"
- "3 matches skipped: their lines changed"
- "Not replaced: a.rs (read-only), b.txt (is not UTF-8 text) and 4 more": the first three are
  named, and the summary line links to all of them (below)

Replacing one line shows a message only for a skip or a failure (FR-011).

Undo: "Put back 5 files", with "Left as they are, changed since: a.rs and 2 more" when some were.

## Files that failed

With more than three, the summary line of the Search view ends with a link, id `search-failures`:
"7 files not replaced", or "7 files not put back" after Undo. It opens a dialog of the same title that
lists each path with its reason, scrolls, and has OK. The link stays until the next replacement or Undo.

## Progress

"Replacing… 340 of 1,000 files" or "Undoing… 340 of 1,000 files", with Cancel, from one second on.

## Screen readers

A match row is named "<line>, replaced by <new text>" while the preview is shown. "Replacing…" and its
count are a status.
