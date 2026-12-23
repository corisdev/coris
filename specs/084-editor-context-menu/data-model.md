# Data model: The editor's context menu

Nothing is saved. All of it lives while the menu, or the References list, is open.

## `coris_workspace::editor_menu`

**Place**: the facts the menu is made from.

| Field | Meaning |
|---|---|
| `definition`, `type_definition`, `implementation`, `references` | a running server for the file answers it |
| `selection` | some text is selected |
| `read_only` | the file cannot be changed |
| `repository` | the file is in a git repository |

**Entry**: `label` (this menu's name), `action` (its registered name), `enabled`.

Rules:

- An entry of the first four facts is absent when the fact is false.
- `selection` decides Add Selection to Chat or Add File to Chat (never both), and enables Explain,
  Cut and Copy.
- `read_only` disables Cut, Paste and Change All Occurrences.
- Without `repository`, the Git group is absent.
- A group without entries is not returned. A line is drawn between the groups returned.

## `coris_lsp::Offers`

Four booleans, as in Place. All false for a file with no ready server.

## `coris_project::references`

**AskedKind**: `References`, `Definitions`, `TypeDefinitions`, `Implementations`. Its words:

| Kind | Heading | Counter | Ask again |
|---|---|---|---|
| References | References to | Reference | references to |
| Definitions | Definitions of | Definition | definitions of |
| TypeDefinitions | Type definitions of | Type definition | type definitions of |
| Implementations | Implementations of | Implementation | implementations of |

`Asked`, `Place` (a result) and `ReferenceList` do not change.

## In `coris_ui`

- **Show**: `Go`, `List`, `Again` (research R5).
- **The open menu**: the popup, the pointer's place, and the subscription that drops it when it is
  dismissed. One per window. Opening another menu, or closing the file's tab, drops it.
