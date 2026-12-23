# Data model: Quick fixes, rename and format (075)

## `coris_lsp`

**`Raw`**: what a server sent and wants back. Private contents; can be cloned, cannot be read outside the
crate.

**`Diagnostic`** gains `raw: Raw`, the original.

**`Snapshot`** (private): `versions: HashMap<PathBuf, i32>` of the open documents, `at: SystemTime`.

### `change`

**`Change`**: `files: Vec<FileEdits>`, by path, each path once, none without edits.

**`FileEdits`**

| Field | Type | Meaning |
|---|---|---|
| `path` | `PathBuf` | absolute |
| `edits` | `Vec<Edit>` | bytes of the text it was made for; sorted, not overlapping |
| `seen` | `Seen` | what that text was |

**`Seen`**: `Open { version }`, or `Disk { modified, len }`.

**`Refused`**: `FilesMoved` (creates, renames or deletes), `Stale(path)`, `Unreadable(path)`, `Marked(path)`
(edits line 1 of a closed file that starts with a byte order mark), `Invalid` (overlap, no `file:` address),
`Foreign` (a command the server does not list).

### `actions`

**`Action`**

| Field | Type | Meaning |
|---|---|---|
| `title` | `String` | one line |
| `group` | `Group` | `QuickFix`, `Refactor`, `More` |
| `preferred` | `bool` | |
| `disabled` | `Option<String>` | why it is not possible now |
| `server` | `ServerKey` | who offered it, and who resolves and runs it |
| `raw`, `asked` | private | what the server sent, and the versions it was asked for |

Order: group, then preferred within `QuickFix`, then serving order, then the server's order.

**`Picked`**: what an action turned into: `change: Option<Change>`, `command: Option<Raw>`. The change is
made first, then the command is run.

### `snippet`

**`Snippet`**: `text: String`, `stops: Vec<Stop>`. **`Stop`**: `number: u32`, `ranges: Vec<Range<usize>>`,
in the order Tab visits them; 0 is last and always there.

**`Placeholders`**: `stops`, `active: usize`, `outer: Option<Box<Placeholders>>`.

| From | On | To |
|---|---|---|
| none | an accepted item with a stop besides `$0` | first stop active |
| none | an accepted item with only `$0` | none, cursor at `$0` |
| any | an item without stops besides `$0`, accepted inside the active place | the same set and stop; the place grows |
| any | an item with stops, accepted inside the active place | its first stop active, this set as `outer` |
| stop *n* | Tab / Shift Tab | the next / the one before; the first stays on Shift Tab |
| last but one | Tab | ended, cursor at `$0`; the outer set goes on, if there is one |
| any | Escape, cursor outside every place, insertion undone | ended |
| any | an edit inside the active place | its range grows or shrinks, the others move |
| any | an edit that cuts across a place | ended |

### `signature`

**`Signatures`**: `items: Vec<Signature>` (never empty), `active: usize`.
**`Signature`**: `label: String`, `docs: Option<String>`, `parameters: Vec<Parameter>`,
`current: Option<usize>`. **`Parameter`**: `range: Range<usize>` in `label`, `docs: Option<String>`.

### `completion`

**`CompletionItem`** gains `snippet: bool`, `from: Option<String>` (the muted text on the right), and
`raw: Raw`. **`Resolved`**: `docs`, `detail`, `extra: Vec<Edit>`. **`CompletionList`** gains `server: String`,
its name for messages.

### `registry`

**`Offers`** gains `code_action`, `rename`, `format`, `format_selection`, `signature`: `bool`.

**`LspEvent::ApplyEdit`**: `server`, the change or why it was refused, and `reply: ApplyReply`.
**`ApplyReply`**: answers once; dropped without an answer, it says "not applied".

## `coris_project`

### `change`

**`FileChange`**: `path`, `edits: Vec<(Range<usize>, String)>`, `disk: DiskVersion`.

**`Prepared`**: `root`, `rel`, `applied: Applied`, `disk`. Made only by `prepare`, so a file that was not
checked cannot be written.

**`Written`**: `root`, `rel`, `applied`, `disk: DiskVersion` after the write.

**`Failed`**: `error: FileError`, and `left: Vec<FileError>`, the files that could not be put back; mostly
empty.

New reasons in `FileError`: "outside this workspace", "inside .git", "reached through a link".

### `indent`

**`Indent`**: `size: usize` (2, 4 or 8), `tabs: bool`.

## `coris_settings`

`EditorSettings.format_on_save: bool`, default `false`; user and project layer.

## `coris_ui`

**`Waiting`** (shell): `label`, `since`, `task`. At most one.

**`WaitingSave`**: the documents not written yet (one for Save, several for Save All), `since`, `task`. Ends with the file written, formatted or not; no other
action replaces it.

**`CodeActions`** (shell): the menu, the note at the cursor, the card at a problem, where the light bulb was
last asked for and whether it shows. The bulb goes at any edit or move to another line.

**`TabEdits`**: document, path, the mark of the text the edits were made for, and the edits. All tabs of a
change are checked and changed in one turn.

**`RenameField`**: document, version, range, input, `Editing | Asking | Refused(reason)`.

**`Completing`** (shell): the last answer with what has been resolved of it, the list that is open (query,
rows shown, selected), an item accepted before it was resolved, and the placeholders of the last item with
their marks.

**`Hinting`** (shell): the open popover (document, where it stands, `Signatures`, the one the user went to)
and the request under way.

**`Shell.replacing.last`** (072): unchanged; a change fills it with one `UndoFile` per file.
