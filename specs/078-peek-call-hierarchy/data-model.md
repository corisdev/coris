# Data model: Peek and callers (078)

All in memory. Nothing is saved.

## `coris_lsp::calls`

| Type | Fields | Notes |
|---|---|---|
| `Direction` | `Callers`, `Called` | |
| `Call` | `name`, `at: Location`, `places: Vec<Location>`, `server: ServerKey`, `raw: Raw` | `at`: the function's own name. `places`: where it is called; for `Called`, in the function above it. Empty only for the function asked about |
| `Calls` | `calls: Vec<Call>`, `more: bool` | One answer; at most 1,000 |
| `CallTree` | `root: Call`, `direction`, `level`, `selected`, `opened` | |
| `Level` | `Closed`, `Asking`, `Failed(String)`, `Open(Calls)`, `Folded(Calls)` | Of the function asked about and of each row |
| `Row` | `id`, `depth`, `kind` | `kind`: `Call`, `Again`, `More`, `Asking`, `Failed(String)`, `None`: an answer without calls, on any level; its text goes by the direction (`contracts/commands.md`, Texts) |

Rules:

- `Closed` → `Asking` when the row is opened; → `Open` or `Failed` when the answer comes. `Open` ↔ `Folded` asks nothing.
  `Failed` → `Asking` when opened again.
- An answer for a row that is not `Asking` is dropped.
- A row marked "again" never leaves `Closed`.
- Identity of a function: `at.path`, `name`, `at.range`.
- `selected` and `opened` are ids that stay when other rows open.

## `coris_lsp::Offers`

New field `calls`: a ready server of the file has `call_hierarchy_provider`.

## `coris_lsp::Standing`

`Off`, `NoServer`, `NotReady(String)`, `Ready(Vec<String>)`; the strings are names of servers, in answering order. A server turned off
by itself in Settings, in a folder that is on, is `NotReady`. With one server ready, it is `Ready`.

## `coris_lsp` registry: lent documents

`OpenDoc` gets `lent: usize` beside `views`. The document closes when both are 0. `ensure` looks only at those with
`views > 0`.

## `coris_project::references`

| Type | Fields | Notes |
|---|---|---|
| `AskedKind` | + `Callers`, `Called` | "Callers of" / "Caller"; "Called by" / "Call" |
| `Peek` | `asked: Asked`, `list: ReferenceList`, `before: Vec<(Asked, ReferenceList)>` | Never without a place. A peek inside the panel pushes on `before`; Back pops |

## `coris_workspace::editor_menu`

| Type | Change |
|---|---|
| `Place` | + `calls`; + `problem`: the cursor's line has one |
| `Entry` | + `reason: Option<String>`, as it may name a folder or a server; + `children: Vec<Entry>` for "Peek ›". No longer `Copy`, only `Clone` |
| `DiffPlace` (new) | `old_side`, `current`, `unserved: Option<String>` (the text of `Standing::reason`), `server: String` (the first of `Ready`, for "cannot list callers"), `definition`, `references`, `calls` |

## `coris_ui`

| Type | Fields | Notes |
|---|---|---|
| `DiffTab.place` | `Option<CodePlace>`: turn (`Option<u32>`, only in a review), file, side, line number, character | Set by a click; dropped when the line is gone. `coris_workspace::nav::Place::Diff` is how Go Back returns to the tab |
| `peek::OpenPeek` | `peek: Peek`, `host`, `shown` (the code's editor, reading, or why not), `focus`, lent files | One per tab |
| `peek::Host` | `File { id, line: Range<usize>, before, … }`, `Diff { id, place: CodePlace, before, … }` | The line the panel hangs from |
| `code_actions::Note` | text, and where: a file and offset, or a diff and its `DiffTab.place` | Without a place: at the top of the diff |
| `before` | scroll offset | Given back when the user closes the panel. The text or the diff gets the focus either way |
| `ReferencesPanel.shown` | `Places(ReferenceList)` or `Calls(CallTree)` | Was `list` |
