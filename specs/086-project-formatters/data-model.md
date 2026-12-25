# Data model: Format on save with the project's own formatter (086)

Everything is in `coris_project::formatter` unless said otherwise.

## Formatter

`Prettier`, `Biome`, `Oxfmt`: name, package, configuration names (R7), kinds of files (R6).

## Config

`Config { formatter, path }`: one configuration file, relative to the folder.

- `place(base, file)`: the configurations from the file's folder up to `base`, nearest folder first.
- `find_all(base)`: every one in the folder, for Settings and for `known`.

## Answer (database, schema 16)

`project_formatter(folder TEXT PRIMARY KEY, json TEXT NOT NULL)`, folder canonical. No row: not answered.

| Value | Meaning |
|---|---|
| `Off` | "Not in This Project", or Off in Settings. Nothing runs, nothing is asked |
| `On { agreed, known, declined }` | `agreed`: formatters. `known`: configurations there when the folder got its first yes, and those agreed to since. `declined`: configurations not to use |

JSON that does not read counts as not answered.

## Decision

`decide(trusted, answer, places) -> Decision`, a pure function:

| Decision | When |
|---|---|
| `Nothing` | Not trusted, `Off`, or no configuration |
| `Ask(Question)` | No answer yet, and a configuration in the nearest place |
| `Run { config, ask }` | See below; `ask` holds a question that can come beside the run |

With `On`, places are read from the nearest up. In a place, a configuration is **usable** when its formatter is
agreed and its path is not declined, and **open** when its formatter is not agreed and its path is not declined.

1. One usable: it runs. An open one beside it, or found on the way, is asked about.
2. Two usable: the one that is `known` runs, if there is exactly one; both are asked about, as two in one place.
3. None usable, one in `known`: stop, nothing runs there; an open one is asked about.
4. None usable, all new: go on to the place above; an open one is asked about.

A question comes once per opening of the folder for the same configurations (memory of the window).

## How answers change

| Pick | Effect |
|---|---|
| Format on Save | `agreed` gets the formatter |
| Prettier / Biome (two in one place) | `agreed` gets the picked one, `declined` the other's path |
| Not in This Project | `Off` |
| Use Biome | `agreed` gets Biome; other configurations in that place go to `declined` |
| Keep As It Is | `declined` gets the new path. It does not go to `known`, so rule 4 still holds |
| A formatter in Settings | as "Use", for every place that has it; its paths leave `declined` |
| A formatter in Settings that is on beside another | it leaves `agreed`, its paths go to `declined` |
| Off in Settings | `Off` |
| Trust taken away | the row is deleted |

`known` becomes `find_all` when an answer turns from none or `Off` to `On`. After that a pick adds only the
configurations it agrees to: another new one, not yet asked about, must stay new, or rule 3 would stop the formatter
that still formats those files.

## Program

`Program { script, version }` from `find_program(base, file, formatter)`, or why not: `NotInstalled`, `Outside`.

## Outcome of a run

`Formatted(text)`, `Unchanged` (also ignored), `NotHandled`, `Failed(reason)`, `Cancelled`.

`reason`: the first line that says something, without `[error]`, the path, `SyntaxError:` and control
characters, with `(line:column)` where the program gives one; at most 200 characters.

## In memory, per window (`coris_ui`)

- Questions asked since the folder was opened, and the files of the save that brought each, with their text as saved.
- The last failure told, per file: cleared when a save of that file was formatted or unchanged.
- Files that were "not handled", until a configuration changes.
