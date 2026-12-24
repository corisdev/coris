# CLAUDE.md

Guidance for coding agents working in this repository. Coris is a Rust-native
agent development environment (ADE): a GPUI desktop app for running and
supervising AI coding agents, with the editor, file and git tools needed to
review their work.

## Sources of truth

Read these before changing code. When they conflict with this file, they win.

| Document | Holds |
|---|---|
| [`.specify/memory/constitution.md`](.specify/memory/constitution.md) | The rules every change must keep. Overrides all other guidance. |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Crates, responsibilities, chosen dependencies, design of each area. |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Commit messages, branch names, releases. |
| [`docs/DESIGN-SYNC.md`](docs/DESIGN-SYNC.md) | Keeping specs in step with `../shoal-design/coris`. |
| `specs/<NNN>-<slug>/` | The feature being built: `spec.md`, `plan.md`, `tasks.md`. The current one is in `.specify/feature.json`. |

## Non-negotiables (short form of the constitution)

1. **Core crates never depend on GPUI.** Only `coris_ui` and `coris` may use
   `gpui-kit`. Logic lives in `coris_settings`, `coris_workspace`,
   `coris_project`, `coris_lsp`, `coris_git`, `coris_terminal`, `coris_agent`;
   views render core state and forward actions. If logic is creeping into a
   view, move it into a core crate.
2. **Core behavior ships with tests in the same change.** Interactive UI
   (focus, input, selection) gets GPUI window tests.
3. **Repository code is untrusted.** Opening a folder executes nothing. LSP is
   off until the user turns it on, each time a folder is opened. Never
   auto-approve an agent tool call the user has not allowed. Trusted folders
   live in SQLite, never in a settings layer.
4. **No credentials.** Never store, log or transmit API keys or tokens. Only
   exception: an MCP server's secrets, in the OS keychain only, never in a
   file, the database, a log or on screen.
5. **Protocol types stay inside their wrapper crate.** ACP, LSP and `git2`
   types must not leak into another crate's public API.
6. **Simplicity.** A new crate, trait or abstraction needs a second concrete
   use. A new dependency must be used in the same change and pinned in
   `[workspace.dependencies]`; prefer the crate `docs/ARCHITECTURE.md` already
   names for that area.

Also: `unsafe` is forbidden; support macOS and Linux and do not make Windows
harder (use `std::path`, no hard-coded separators or shells).

## How to work

Use judgment on trivial tasks.

### 1. Think before coding

- State your assumptions. If a request has more than one reasonable reading,
  name them instead of silently picking one.
- If something is unclear, stop and ask. If a simpler approach exists, say so.
- **Exception:** when `spec.md`, `plan.md` or `tasks.md` already decides a
  question, follow it and do not ask again. Ask only about what they leave open
  or get wrong, and propose fixing the spec rather than drifting from it.

### 2. Simplicity first

- Write the minimum code that solves the problem. No unrequested features,
  options, configurability or "future-proofing".
- No single-use helpers, traits or generics. Three similar lines beat a
  premature abstraction.
- If you wrote 200 lines and it could be 50, rewrite it.

### 3. Surgical changes

- Touch only what the task needs. Match the surrounding style, naming and
  module layout, even where you would do it differently.
- Do not refactor, reformat or "improve" adjacent working code. Mention
  unrelated problems instead of fixing them in the same change.
- Remove imports, functions and files your change made unused; leave
  pre-existing dead code alone unless asked.
- Every changed line should trace back to the request.

### 4. Goal-driven execution

- Turn the task into checks you can verify: "fix the bug" becomes "write a test
  that reproduces it, then make it pass"; "add validation" becomes "tests for
  the invalid inputs, then make them pass".
- For multi-step work, state a short plan with a check for each step, and loop
  until every check passes.
- Do not report a task as done until the quality gates pass. If something is
  skipped or still failing, say so plainly with the output.

## Quality gates

Run before declaring any change done (toolchain pinned in
`rust-toolchain.toml`):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

While iterating, scope to the crate you touch (`cargo test -p coris_git`,
`cargo clippy -p coris_ui --all-targets -- -D warnings`), then run the full
gates once at the end. Clippy forbids `dbg!` and `todo!`.

For visual work, compare the real window with the design screen:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> [view]
```

The views (`files`, `search[=query]`, `changes`, `graph`, `chat`, `settings`, …)
are listed at the top of `crates/coris_ui/examples/shot.rs`.

## Spec Kit workflow

Each milestone is one feature under `specs/<NNN>-<slug>/`, built on branch
`<type>/<NNN>-<slug>`: specify → plan → tasks → implement (skills in
`.claude/skills/speckit-*`).

- Implement tasks in order and tick them in `tasks.md` as they are done.
- Specs describe behavior; structure lives in `docs/ARCHITECTURE.md`. When a
  change alters the architecture (new crate, dependency, data flow), update
  that document in the same change.
- A plan that breaks a constitution principle must name it and justify it in
  its Complexity Tracking section.
- Screens come from `../shoal-design/coris`; record the design commit in the spec's
  **Design reference** block. The design decides layout, sizes, colors and
  labels, not data models or crate boundaries.

The `speckit-*` skills are generated by Spec Kit and overwritten on update, so
do not edit them. Where they differ from these rules, these rules win:

- `speckit-tasks` calls tests optional. Here, a task that adds core behavior
  includes its test, and one that adds interactive UI includes a GPUI window
  test.
- `speckit-implement` checks and extends ignore files. Skip that step unless a
  task produces files that `.gitignore` should cover.
- `speckit-specify` says a hook creates the branch. No hook is registered here,
  so it creates none; name the branch as described above.
- `speckit-plan` dispatches a research agent per unknown. Research directly, and
  use a subagent only for a large, independent investigation.

## Git

- Conventional Commits, checked by `.githooks/commit-msg` and CI:
  `<type>(<scope>): <subject>`, imperative, lower-case, no period, ≤ 72 chars,
  spec number at the end: `feat(git): interactive rebase from the Git Graph (025)`.
- Scopes: crate name without `coris_` (`ui`, `git`, `agent`, …), `app`,
  `spec`, `design`, `deps`, `release`. Specs use `docs(spec)`.
- Commit or push only when asked. Never commit on `main`; rebase rather than
  merge; never commit secrets or `target/`.
- In `coris_git`, reads go through `git2`; writes (stage, commit, discard) and
  network operations go through the `git` CLI so hooks and credential helpers
  behave as in a terminal. Keep it that way.
