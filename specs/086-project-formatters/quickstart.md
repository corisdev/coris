# Quickstart: checking 086

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Core tests (`coris_project`, `coris_workspace`)

A stub `node` on the `PATH` given to `run` plays the programs; no network and no Node.js in the gates.

| Test | Proves |
|---|---|
| Every configuration name; the key in `package.json` and `package.yaml`; a broken `package.json` | FR-001 |
| `place` and `find_all` start no process | FR-001, FR-018 |
| `decide`: each rule; not trusted; `Off`; a formatter not agreed to; two packages; a new one beside and below | FR-003, FR-004, US1, Edge Cases |
| Each pick changes the answer as in the table; JSON there and back; broken JSON | FR-005 |
| `find_program`: nearest one, not above the folder, a link out of it, not on the `PATH` | FR-002, FR-018 |
| A file reached through a link out of the folder makes no job | Edge Cases |
| Arguments of each formatter, for Prettier 2 and 3; ignore files above the configuration; git-ignored with oxfmt | FR-008, FR-011 |
| Outcomes: the table of R3, one row each, Biome 1 too | FR-011, FR-012 |
| Hangs, prints without end, starts a child: over at the limit and no process of the group is left | FR-009, SC-004 |
| Reasons: the real error texts of the three, control characters, a long line | FR-015 |
| `edits` applied to the old text gives the new one; semicolons and quotes keep the cursor's code; the deadline | FR-014 |
| Schema 15 to 16; trust taken away from the folder or one above deletes; still trusted through another keeps | FR-005, FR-007 |

## Window tests (`coris_ui`)

- The first save writes at once and asks; each answer; ×, then again after reopening; none in a folder that is
  not trusted, with a dialog open, on auto save (FR-006, FR-018).
- A file edited between the save and "Format on Save" is not saved again; after Save All the others are.
- An open question closes when Settings answers it or trust is taken away.
- Save and Save All format, one undo step, cursor and scroll kept; an edit during the wait; Cancel; closing the tab.
- Save As, Save without Formatting, the closing dialogs: no run.
- Failure shown once, again after a formatted save; the file is on disk each time.
- Not handled goes to the language server, once; a failure does not (FR-012).
- Settings: each state, a pick, Off, the trust question, no settings file changed.
- Format Document without a server; its failure changes nothing.
- Two windows: an answer in one counts in the other. A worktree uses the folder's answer.

## With the real programs (ignored tests; need Node.js and network)

`cargo test -p coris_project --test formatters_real -- --ignored` installs the three into a temporary folder and
compares, byte for byte, with each program's own run over the same folder, ignored files among them (SC-003).
Files with `\n` line ends: others keep theirs by design. To run on macOS and on Linux (R1).

## By hand

1. A real project with Prettier: open, trust, save, answer, save again. Compare with cards 1 and 3 of
   `ProjectFormatter.dc.html`.
2. Add a `biome.json` beside `.prettierrc`, then one in a package below: card 2.
3. Delete `node_modules`, break the code, stop the program with a plugin that waits: card 4.
4. Settings › General for the folder: card 5.
5. A file of 500 lines feels immediate; `ps` between saves shows no formatter (SC-005, SC-006).
