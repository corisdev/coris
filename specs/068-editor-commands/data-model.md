# Data Model: Editor commands of the menus

Signatures are in [contracts/core-api.md](./contracts/core-api.md).

## Core (`coris_project::edit`)

### Sel

| Field | Type | Meaning |
|---|---|---|
| `range` | `Range<usize>` | Bytes in the text, on character boundaries. Empty: a cursor. |
| `reversed` | `bool` | The cursor is at the start. False when empty. |

A list of `Sel` is never empty and has the active one first. The functions accept overlapping ones
and return none: those that meet become one (FR-016).

### Edit

| Field | Type | Meaning |
|---|---|---|
| `span` | `Range<usize>` | The part of the text replaced: from the first to the last change. |
| `text` | `String` | What replaces it. |
| `selections` | `Vec<Sel>` | The selections in the new text. |

### CommentForms

| Field | Type |
|---|---|
| `line` | `Option<&'static str>` |
| `block` | `Option<(&'static str, &'static str)>` |

| Files | `line` | `block` |
|---|---|---|
| Rust, JavaScript, TypeScript, TSX, Go, C, C++, `.jsonc` | `//` | `/*` `*/` |
| TOML, YAML, shell, Python | `#` | none |
| CSS | none | `/*` `*/` |
| HTML, Markdown | none | `<!--` `-->` |
| Plain text, `.json` | none | none |

Toggle Line Comment is enabled with either form, Toggle Block Comment only with `block`.

## Core (other crates)

- `coris_git`: the changed rows of a text, `Vec<Range<usize>>`, zero-based, in order, never touching.
  An empty range is a removal; its row is the one after the removed lines.
- `coris_workspace::palette::Scope::Line`: the prefix `:`; allows no group of results.
- `coris_settings::EditorSettings.render_whitespace: bool`, default `false`, layered like `word_wrap`.

## Window (`coris_ui`, in memory)

### Added to `OpenDoc`

| Field | Meaning | Ends |
|---|---|---|
| `steps: Vec<EditStep>` | Commands applied, for Undo and Redo (R2). At most 1,000. | the text is loaded anew |
| `occurrences: Option<Occurrences>` | Needle, whole word or not, selections set last (R6). | an edit, or other selections |
| `expansion: Option<Expansion>` | The selections before each Expand, and those set last (R6). | an edit, or other selections |
| `own_text: Option<SavedMark>` | The text Coris last wrote into the buffer (R9). | the next such write |

`EditStep`: `before` and `after` (`SavedMark`), `span`, `caret` (what the component selects after Undo
and Redo), `selections_before`, `selections_after`.

### Added to `Shell`

| Field | Meaning |
|---|---|
| `last_edit: Option<LastEdit>` | Path, line and column where the user's last edit ended (FR-008). |
| `line_changes` | Per open file, the rows changed since the last commit, and the read on its way (R7). |

`last_edit` follows a rename and Save As…, and outlives the tab. Neither is saved.

### SaveAll (result)

`skipped: Vec<String>` (names with an open notice) and `failed: Vec<String>` (messages with name and
reason). Both empty: no message.
