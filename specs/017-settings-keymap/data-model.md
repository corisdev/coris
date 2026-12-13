# Data model: Settings, Keymap page

Plain types live in `coris_settings::keymap`, with no GPUI. The catalogue and the page state live in `coris_ui::keymap_view`. Keys are always GPUI keystroke text: modifiers joined by `-` in GPUI's order, and chord steps separated by one space (research R3).

## KeymapEntry (`coris_settings::keymap`)

One entry of `keymap.json`. It is a User binding.

| Field | Type | Rule |
|---|---|---|
| `keys` | `String` | one combination or a two-step chord; never empty |
| `action` | `String` | a GPUI action name, `namespace::Name` |
| `when` | `Option<String>` | a key context; `None` means everywhere; omitted from the file when `None` |

Read with `read_keymap(path) -> (Vec<KeymapEntry>, Vec<Skipped>)`:
- A missing file gives no entries and no skips.
- A file that is not a JSON array gives one skip, "not a list", and no entries.
- An element that is not an object, or that lacks `keys` or `action` as strings, gives a skip.

`write_keymap(path, &[KeymapEntry])` writes a pretty-printed array atomically.

## Skipped

| Field | Type | Rule |
|---|---|---|
| `index` | `usize` | 1-based position in the file's array; 0 for the whole file |
| `reason` | `String` | "not a list", "not an object", "no keys", "no action", "unknown action <name>", "unreadable keys <keys>" |

The last two reasons are added by `coris_ui` when it builds the GPUI binding (research R4).

## DefaultBinding (`coris_settings::keymap`)

A catalogue action as the base keymap binds it. `coris_ui` fills it from the window's keymap snapshot.

| Field | Type | Rule |
|---|---|---|
| `action` | `String` | GPUI action name |
| `keys` | `Option<String>` | `None` when the base does not bind the action ("Not set") |
| `when` | `Option<String>` | the base binding's context |

## Source

`Default`, `User` or `NotSet`.

## Row (`coris_settings::keymap`)

One row of the table, in catalogue order. Built by `resolve(defaults: &[DefaultBinding], user: &[KeymapEntry]) -> Vec<Row>`.

| Field | Type | Rule |
|---|---|---|
| `action` | `String` | |
| `keys` | `Option<String>` | the last user entry for the action if there is one, else the default |
| `when` | `Option<String>` | the user entry's `when` if there is one, else the default's |
| `default_keys` | `Option<String>` | for Reset and for Changed |
| `source` | `Source` | `User` when a user entry exists and its keys differ from the default; else `Default`, or `NotSet` when there are no keys |
| `conflict` | `Option<String>` | the first other row's action with equal keys and an overlapping context (research R5) |

User entries for actions outside the catalogue are kept in the file and applied, but they are not rows.

## Filter and query

- `Filter`: `All`, `Changed` (rows whose source is `User`) or `Conflicts` (rows with `conflict`). `counts(rows) -> (changed, conflicts)` gives the label counts and the footer counts. Both counts always describe the whole keymap (spec edge case).
- `Query`: `Text(String)`, which matches the action label case-insensitively as a substring, or `Keys(String)`, which matches rows whose keys equal the pressed combination or start with it followed by a space (research R7). The query is applied to the labels the catalogue gives, so `filter_rows(rows, labels, filter, query)` takes the labels as a parameter.

## Changes

`set_binding(user, action, keys, when, default) -> Vec<KeymapEntry>` returns the new file content:
- Recording or adding replaces the action's entries with one entry. When `keys` and `when` equal the default, it removes them instead.
- `reset(user, action)` removes the action's entries.
- The order of other entries is kept. A new entry goes last, so it wins over equally specific earlier ones (FR-011).

## Key caps

`key_caps(keys: &str, mac: bool) -> Vec<Vec<String>>` gives one list per chord step (research R8).

## Catalogue (`coris_ui::keymap_view`)

`CATALOGUE: &[CatalogueAction]` lists the actions in table order (research R10).

| Field | Type |
|---|---|
| `action` | `&'static str`, the GPUI action name |
| `label` | `&'static str` |
| `group` | `KeymapGroup`: `General`, `Sessions`, `FilesSearch`, `Git`, `Editor` or `Terminal`; headings GENERAL, SESSIONS AND AGENTS, FILES AND SEARCH, GIT, EDITOR, TERMINAL |

## KeymapBase (`coris_ui`, GPUI global)

`Vec<KeyBinding>`: the window keymap snapshot taken after every `init` (research R4).

## KeymapPage (`coris_ui`, a field of `Shell`)

| Field | Type | Rule |
|---|---|---|
| `user` | `Vec<KeymapEntry>` | the file as last read or written |
| `skipped` | `Vec<Skipped>` | from the last read and apply |
| `filter` | `Filter` | default `All` |
| `search` | `Entity<InputState>` | created the first time the page renders |
| `keys_query` | `Option<String>` | set by a key combination in the search field; cleared by typing |
| `recording` | `Option<Recording>` | at most one row records at a time |
| `written` | `Option<PathBuf>` | set after a write, for the status bar |

### Recording

| Field | Type | Rule |
|---|---|---|
| `action` | `String` | the row being recorded |
| `first` | `Option<String>` | the first combination, waiting up to 1 s for a second step |
| `timer` | `Option<Task<()>>` | ends the wait; dropped when the second step comes |

The recording moves through these states:

| From | Event | To |
|---|---|---|
| idle | press a binding or "+ Add" | `Recording { first: None }` |
| `first: None` | a combination | `first: Some(k)`, timer started |
| `first: Some(k)` | a combination within 1 s | binding `k step2`, saved, idle |
| `first: Some(k)` | 1 s passes | binding `k`, saved, idle |
| any recording state | Escape | idle, nothing changes |
