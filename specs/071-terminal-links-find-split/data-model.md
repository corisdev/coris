# Data Model: Terminal links, find and split (071)

Nothing here is saved. Signatures are in [contracts/core-api.md](./contracts/core-api.md).

## Link (`coris_terminal::links`)

| Type | Fields | Meaning |
|---|---|---|
| `Span` | `row: i32`, `cols: Range<u16>` | Cells of one row, rows counted as in `Point`. |
| `Candidate` | `spans: Vec<Span>`, `text: String`, `names: Named` | A reading of the text at one cell. `text` is what the cells said. |
| `Named` | `Web(String)` or `Path { path, line, column }` | What it names, not checked. Line and column count from 1. |
| `Places` | `now`, `start`, `folders`, `home` | Where a relative path is looked for, in this order. |
| `Link` | `candidate`, `target` | A candidate that was found. |
| `LinkTarget` | `Web(String)`, `File { path, line, column }`, `Folder(PathBuf)` | What a click opens. |

Rules:

- `spans` covers the name and its position, one entry per row, top to bottom.
- `Web` passed the checks of research R3. `File` was a regular file and `Folder` a folder inside
  `folders` when looked up.
- `LinkTarget::label()` is the tooltip and what Copy Link copies: the address, or the full path with
  `:line:column` when known.

**In a pane** (`TerminalPane.link`):

```text
none ──key held, pointer on a cell──▶ looking up ──found──▶ underlined ──press──▶ pressed
  ▲                                       │                     │                    │
  ├── nothing found ──────────────────────┘                     │                    │
  ├── key released, pointer off, text changed ──────────────────┘                    │
  └── released: on the same link it opens; elsewhere nothing ────────────────────────┘
```

A new pointer cell while looking up starts again; the older answer is dropped. After the text changed
under a still pointer, a look-up waits until it has been the same for 100 ms.

## FindBar: the search of one terminal (`coris_ui::terminal_find`)

| Field | Meaning |
|---|---|
| `query: coris_project::search::Query` | Text and the three options. |
| `matcher: Option<Result<Matcher, String>>` | Compiled query, or the error the bar shows; `None` for an empty one. |
| `found: Found` | The last count, below. |
| `counting: Option<Task<()>>` | The count that runs, one at a time; a new query drops it, and its answer with it. |
| `stale: bool` | Output arrived during the count: it asks for another. |

Rules:

- The bar exists only while it is open. Closing it drops all of this, keeps the selection and stops
  holding the view.
- An empty query and an invalid one have no matches; the counter is empty or the error shows.
- The counter: "K of N"; "No results"; "10,000+" when N is over 10,000.
- When nothing is selected by the search any more, `current` keeps its last value, held in `1..=N`.

## Found (`coris_terminal::find`)

| Field | Meaning |
|---|---|
| `Found.total: usize` | All matches, exact also above 10,000. |
| `Found.current: Option<usize>` | The number of the selected match, from 1, top to bottom; `None` when the selection is not a match. Never above `total`. |

## Terminal group (`coris_terminal::groups`)

| Field | Meaning |
|---|---|
| `TerminalGroups.groups: Vec<Group>` | In the order of the bar. |
| `Group.ids: Vec<TerminalId>` | One to four, left to right. |
| `Group.shares: Vec<f32>` | Widths; as many as `ids`; their sum is 1. |

Rules:

- Every open terminal is in exactly one group. An empty group does not exist.
- The ids of all groups, in order, are the order of `TerminalList.tabs`.
- `open` adds a group at the end; `split` puts the new id right after its source and gives each half
  of the source's share; `close` spreads the freed share in proportion.
- A divider moves width only between its two neighbours, and leaves each at least 20 columns, or its
  present width if that is less.

## Changes to existing types

| Type | Change |
|---|---|
| `SpawnCommand` | `shell: bool`, default false: a shell the user types in. Set by New Terminal, Open in Integrated Terminal, New Terminal in Folder, Split, Run and the shell a session gets when its CLI cannot open it (`CliLaunch::Shell`); not for tasks, `[run]` commands or agents' CLIs. |
| `Screen` | `matches: Vec<Span>`: the matches in view, empty without a search. |
| `coris_workspace::menu::Source` | `TerminalFolders`. |
| `TerminalList` | `groups: TerminalGroups`. |
| `TerminalPane` | `link`, `find: Option<Entity<FindBar>>`, `EventEmitter<PaneEvent>`. |
| `PaneEvent` | `Open(LinkTarget)`, `Split`. |

`TerminalList.tabs` is changed by `pop` and `last_mut` right after opening a terminal
(`agent_sessions.rs`, `terminals.rs`). A split opens its tab at the end like the rest, sets it up,
then moves it next to its source.
