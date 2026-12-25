# Contract: texts and places (086)

Layout: `screens/ProjectFormatter.dc.html`, cards 1 to 6.

## The question (toast, key `formatter-<folder>`, stays)

| Case | First line | Second line | Buttons |
|---|---|---|---|
| One | Format with Prettier on save? | web · Runs the Prettier installed in this project. Its configuration and plugins are code from the repository. | **Format on Save**, Not in This Project, × |
| Two in one place | Format on save? | web · Runs the formatter installed in this project. Its configuration … | Prettier, Biome, Not in This Project, × |
| Another one later | Format with Biome on save? | web/admin · New here: biome.json. Runs the Biome installed … | **Use Biome**, Keep As It Is, × |

Bold is the blue button. With two in one place there is none, as Coris cannot tell which one is meant. The icon is
the one of card 1. The toast takes no focus. Its buttons are reached with Tab and have their labels as names; it is
announced as the other toasts are.

## Failures

| When | First line | Second line |
|---|---|---|
| Save | Saved without formatting | Prettier: Property assignment expected (6:14) |
| Save All | Saved without formatting | refunds.ts: Prettier: … · as `075` joins them |
| Not installed / outside / no Node.js | Saved without formatting | the three texts of R4 |
| Over 2 s | Saved without formatting | Prettier did not answer in time |
| Save All, over 10 s for all | Saved without formatting | There was no time left for the formatter |
| Format Document | Not formatted | as above |
| Format Document, not handled and no server for it | Not formatted | No formatter handles this file |

The same reason for the same file shows once (data-model). `Formatting…` with Cancel in the status bar after a
second, as in `075`.

## Settings › General › FILES

Row "Project formatter" under "Format on save", at a folder's scope only. No dot, no Reset.

| State | Hint | Chip |
|---|---|---|
| On | .prettierrc · Prettier 3.10.3 | Prettier |
| On, not installed | .prettierrc · Not installed in this project | Prettier |
| Off | Found: Prettier, Biome | Off |
| Several packages | Each where its configuration is nearest | Prettier, Biome |
| None | Prettier, Biome or oxfmt, by their configuration | None found (disabled) |

The menu is the one of the Appearance page (`select_menu`): Off, then what `find_all` found, each with its
configuration. A pick in a folder that is not trusted opens the question of trust first ("Format web with
Prettier?", "Trust and turn on"); Cancel leaves it off. With several on, picking one of them turns it off.

"Format on save" now has the hint "Language server, if no project formatter is on".

## Format Document

Enabled when the server offers it, as today, or when a formatter is on for the folder and handles the file by its
extension or by an earlier run. Format Selection does not change.
