# Data model: Application menu bar

## Core: `coris_workspace::menu` (no GPUI, R1)

**`Menu`**: one top-level menu.

| Field | Type | Notes |
|---|---|---|
| `name` | `&'static str` | "File" … "Help", and "Coris" for the macOS menu |
| `items` | `&'static [Item]` | in board order |

**`Item`**

| Variant | Fields | Notes |
|---|---|---|
| `Action` | `label`, `action: &'static str`, `owner: &'static str` | `action` is a GPUI action name ("editor::Save"); `owner` the spec of FR-012 ("018-editor") |
| `Toggle` | same as `Action` | drawn with a check mark when its `Check` is on (below) |
| `Submenu` | `label`, `contents: Contents`, `owner` | |
| `Separator` | — | |

**`Contents`** of a submenu: `Fixed(&'static [Item])` (Appearance, Editor Layout),
`Dynamic(Source)` (Open Recent, New Session in Folder, and Preferences, whose pages `coris_ui` lists
from the Settings navigation), `Off` (sent disabled and empty, R6).

**`Platform`**: `Macos`, `Other`.

**Functions** (each unit tested):

- `MENUS: &[Menu]`: the nine menus of `contracts/menus.md`.
- `for_platform(Platform) -> Vec<(Menu, Vec<Item>)>`: each menu with the items sent for that
  platform; on `Macos`, the Coris menu first and the items it takes removed from File and Help
  (FR-006, R8); on `Other`, `MENUS` unchanged.
- `palette_title(menu: &str, label: &str) -> String`: `"<Menu>: <label>"`, trailing "…" removed.
- `palette_entries() -> Vec<PaletteEntry>` (`title`, `aliases`, `action`): one for every action of
  an `Action` or `Toggle` item, including those inside `Fixed` submenus, titled by its first
  occurrence in menu order (except New Session, which takes "Session: New Session"); the titles of
  its other occurrences become aliases.

Validation: every action name is `namespace::Name`; labels are unique within a menu; no menu starts
or ends with a separator, and no two separators are adjacent.

## UI: `coris_ui::menus` (GPUI)

**`MenuState`** (`PartialEq`, compared before each `set_menus`, R6):

| Field | Type | Source |
|---|---|---|
| `checks` | set of action names that are on | word wrap and blame of the active file tab, the two sidebars shown |
| `recent` | `Vec<(String, PathBuf)>` (label and path, at most 10) | `coris_workspace` recents, newest first, without the open workspace |
| `folders` | `Vec<String>` | the workspace folders' names |

**Actions** declared here (namespace `menu`): every `menu::…` of `contracts/menus.md`;
`OpenRecentEntry { index: usize }`, `NewSessionInFolder { index: usize }` and
`OpenSettingsPage { index: usize }` (index into the Settings navigation) carry their argument. `agent::StopTurn` and
`agent::MarkSessionDone` are added to `agent_sessions`' actions.

**Handlers**: on `Shell`'s root element, each registered under its **When** condition of the
contract, so `Window::is_action_available` is the enabled state for the menu and the palette
(R2).

## State transitions

- A menu opens (macOS): the platform asks availability per item → handler present → enabled.
- `MenuState` changes (toggle, recents, folders) → `set_menus` with the new snapshot.
- A handler is registered or dropped as its condition changes on the next render; no menu rebuild
  is needed for enabled state.
