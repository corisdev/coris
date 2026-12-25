# Research: Format on save with the project's own formatter (086)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

**Tried on 2026-12-25** on macOS (Apple silicon, Node.js 26.15), in temporary repositories, with Prettier
3.10.3 and 2.8.8, Biome 2.6.12 and 1.9.4, oxfmt 0.84.0. Text on standard input, the path as an argument.

| Given | Prettier | Biome 2 | Biome 1 | oxfmt |
|---|---|---|---|---|
| A file it formats | 0, new text | 0, new text | 0, new text | 0, new text |
| Broken code | 2, no output | 1, no output | 1, no output | 2, no output |
| A kind it does not know | with `-u`: 0, no output | 1, the text as given | 1, the text as given | 1, no output, "Unsupported file type" |
| Formatter turned off for the file | – | 1, the text as given | 1, the text as given | – |
| Ignored by its own rules | 0, the text as given | 0, the text as given | 1, the text as given | 0, the text as given |
| Ignored by `.gitignore` only | 3: as given; 2: formats | as given, if its `vcs` is on | as given, if its `vcs` is on | **formats**, but its own run over the folder leaves the file out |
| Configuration it cannot read | 2, no output | 1, no output | not tried | 1, no output |

Median of 7 runs, from start to end of the process:

| Lines | Prettier | Biome 2 | oxfmt |
|---|---|---|---|
| 500 | 84 ms | 40 ms | 37 ms |
| 5,000 | 180 ms | 48 ms | 40 ms |

## R1. Biome does respect ignored files, when the path is the real one

**Decision.** The working folder and the file's path are always canonical paths. No second question to Biome.

**Why.** The spec's trial found that Biome formats an ignored file. Here the same happened as long as the path
went through a symbolic link (`/tmp` on macOS); with the real path Biome 2 answered "is ignored" and gave the
text back. That is the likely cause of the spec's result, which was made on another machine and not repeated
there; the ignored test with the real program (quickstart) covers Linux too. Canonical paths are needed
anyway to refuse a file that leaves the folder.

**Weighed.** `biome format <path>` beside each run, to see "No files were processed": a second process per
save, and it reads the file on disk and not the editor's text.

## R2. Ignore files

**Decision.** Rules are read up to the workspace folder, also above the configuration:

- **Prettier 3**: one `--ignore-path` for each existing `.gitignore` and `.prettierignore`, from the
  configuration's folder up.
- **Prettier 2**: takes one only (the last wins): the nearest `.prettierignore`.
- **oxfmt**: `--ignore-path` for each existing `.prettierignore` (one that is missing is an error), and Coris
  itself checks `.gitignore` with `coris_project::IgnoreRules` before it starts the program.
- **Biome**: nothing; it finds its own.

**Why.** Prettier and oxfmt look in the working folder only. With a configuration in `web/pkg` and
`.prettierignore` in `web`, both formatted an ignored file until they were told of it. A file ignored
anywhere up to the workspace folder is left alone, which is the safe side of FR-011.

## R3. Telling the outcomes apart

**Decision.** By exit code and output, not by words, with one exception:

| Outcome | Sign |
|---|---|
| Ignored / unchanged | 0 and the text as given |
| Formatted | 0 and another text |
| Not handled | Prettier (`--ignore-unknown`): 0 and no output. Biome 2: 1 and the text as given. oxfmt: 1 and "Unsupported file type" |
| Failed | everything else, no output for a text that is not empty, output that is not UTF-8 |

- **Biome 1** answers the same for ignored, turned off and unknown. For a kind Biome knows (R6) Coris takes it as
  ignored and leaves the file alone; else as not handled.
- An empty file starts no program.
- "Not handled" goes on to the language server as in `075`; "ignored" does not.

**Weighed.** `prettier --file-info`: a second process.

## R4. The program: `node` with the package's own script

**Decision.** `<dir>/node_modules/{prettier,@biomejs/biome,oxfmt}/package.json`, from the file's folder up to the
workspace folder. Its `bin` names the script; Coris runs `node <script> <arguments>`. The package's folder and
the script must be inside the workspace folder once links are followed.

**Why.** `node_modules/.bin/*` are shell scripts with pnpm and `.cmd` files on Windows, so running them is
running a shell (FR-008), and a check on them says nothing about where they lead. `package.json` gives the
version for the row in Settings and for R2 at the same time. Biome's script starts its native program as a
child, so the whole process group is ended (R5).

**Reasons shown**: "Prettier is not installed in this project"; "Prettier is installed outside this folder"
(a linked package or a shared store); "Prettier needs Node.js, which was not found".

**Weighed.** Biome's native program directly: its package name depends on platform and C library.

## R5. Running it

**Decision.** `coris_project::formatter::run`: no shell, only the environment the language servers get plus
`NO_COLOR=1` and without `FORCE_COLOR`, in the configuration's folder, in its own process group. One thread
writes the input, two read; output is capped at 20 MiB and the error text at 64 KiB. At the deadline, on cancel
and when the handle is dropped the group is killed. The kill of `worktree_setup::Stopper` becomes a shared
function, as this is its second use there.

**Input.** The editor's text: `\n` line ends, no byte order mark. The answer goes through `doc::normalize`, and
the file is written with its own ending and mark, as today.

## R6. Which files bring the question

**Decision.** A fixed list of extensions per formatter in `coris_project::formatter`, for two things: asking the
question (nothing may run before the answer), and enabling Format Document without a run.

- All three: `js mjs cjs jsx ts mts cts tsx json jsonc css scss graphql gql vue md yaml yml`
- Prettier and oxfmt also: `json5 less html mdx hbs`
- Biome and oxfmt also: `svelte astro` (Prettier needs a plugin for them)

Each kind was tried with the versions above; an older one may know fewer, and then answers "not handled". Biome
formats `html` only when its configuration says so, so it is not in its list.

After the yes every file goes to its formatter, so kinds that a plugin or the configuration adds work. The
answer "not handled" is remembered in memory per file until a configuration changes, so `schema.sql` costs one run.

## R7. Configuration files

**Decision.** By name:

- **Prettier**: `.prettierrc`, `.prettierrc.{json,json5,yaml,yml,toml,js,mjs,cjs,ts,mts,cts}`,
  `prettier.config.{js,mjs,cjs,ts,mts,cts}`, and the key `prettier` in `package.json` or `package.yaml`.
- **Biome**: `biome.json`, `biome.jsonc`, `.biome.json`, `.biome.jsonc`.
- **oxfmt**: `.oxfmtrc.json`, `.oxfmtrc.jsonc`, `oxfmt.config.{ts,mts}`.

The names are those in the installed packages. For `oxfmt.config.*` each ending was tried: `js mjs cjs cts` are not
found by themselves. `.editorconfig` alone does not count.
`node_modules` and what Git ignores are not searched for the list in Settings.

## R8. The answer, and what "new" means

**Decision.** Per folder: off, or the agreed formatters with two lists of configuration paths relative to the
folder: `known` (there at the first yes, or agreed to since) and `declined`. Rules in [data-model](./data-model.md).

**Why.** The spec treats two cases differently: a package that had Biome all along must not be formatted by
the Prettier above it, while files Prettier formatted go on with it when a Biome configuration appears later.
Only the list of what was there tells them apart. Relative paths make the answer hold in a worktree.

**Weighed.** Only the names of the formatters: cannot tell the two cases apart. A pick order between two
formatters: agreeing to Biome in one package would change the pick in another.

## R9. Where the answer is kept

**Decision.** Schema 16, `project_formatter(folder TEXT PRIMARY KEY, json TEXT)`. `coris_workspace` keeps the JSON
opaque, as `agent_options` does. `set_trusted(folder, false)` deletes, in the same transaction, the answers of
every folder that is then no longer trusted. Read from the database at each save, so two windows agree.

## R10. Only what differs

**Decision.** `coris_project::formatter::edits(old, new)` with `similar` 2.7: lines first, then words inside changed
lines, with a deadline of 200 ms, after which the rest is one edit.

**Why.** `coris_lsp`'s `reduce` splits only while white space alone differs. Prettier also adds semicolons and
changes quotes: from the first one on, `reduce` gives one large edit and the cursor jumps. `similar` 2.7.0 is
already built through `gpui-component`, so nothing new is compiled.

**Weighed.** `coris_git`'s diff: whole lines, so the cursor inside a changed line is lost.

## R11. Saving

**Decision.** `format_first` of `075` stays the one place where a save waits. A file waits when its folder is
trusted and has a formatter on, or as today for the language server. Finding, running and comparing happen off
the interface's thread. With no answer yet the file is written at once and the search for a configuration
follows it, so the question cannot delay a save.

- 2 s per file from its own start, shared by the formatter and, when it does not handle the file, the server.
- Four formatters at a time; all files of one save written within 10 s.
- The edits are checked against the text that was sent, not the text at the end.

## R12. The question is a toast with choices

**Decision.** `Toast` gets a row of choices beside its one action. The question is keyed by folder, stays, and
closes with ×. It does not show while a dialog is open; the next save asks. A press reads the database again: if
another window answered, the toast only closes. It also closes when the answer or the trust changes in this window.

## R13. Worktrees

**Decision.** A file in a linked worktree uses the answer and the trust of the folder it belongs to, from the list
the Git panel holds (`git_panel::Source`). The worktree's own root, plus the folder's place in the repository,
takes the place of the folder for configuration, program and ignore rules.
