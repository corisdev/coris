# Quickstart: Welcome screen

How to check `009-welcome` end to end. Ids are in [contracts/ui.md](./contracts/ui.md); types in
[data-model.md](./data-model.md).

## Gates (SC-001)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Scoped while iterating: `cargo test -p coris_git clone`, `cargo test -p coris_agent guide`,
`cargo test -p coris_ui welcome`.

## Visual check (SC-002)

```sh
cargo run -p coris_ui --features visual-test --example shot -- /tmp /tmp/welcome.png welcome
```

Compare with `../shoal-design/coris/screens/Welcome.dc.html` at 1440×900: column 720, buttons 36, recent
rows 52, agent rows 40, within 1 px. The `welcome` view ignores the folder and shows an empty
workspace with the sample rows of research R9. Expected difference: no mark in the title bar
(research R3).

## Manual scenarios

1. **Start empty** (US1): with "When Coris starts" left at its default (Welcome), open a folder,
   quit, start.
   The welcome screen shows; title bar "No workspace open"; no sidebars; status "Ready".
2. **Open folder** (US2.4): Open folder → pick a directory → main window with that folder. Quit and
   start with Welcome: it is the first RECENT row with "· 1 folder".
3. **Workspace file** (US2.5): Open workspace file → pick a `.coris-workspace` → its folders open.
4. **Missing recent** (US2.7): delete a folder listed in RECENT, click its row: a warning, the
   welcome screen stays.
5. **Reopen last** (US1.4): set "Reopen last workspace", open a folder, quit, start: it reopens.
   Delete it, start again: the welcome screen.
6. **Clone** (US2.6): `git init --bare /tmp/r.git`; Clone repository → type `/tmp/r.git` → Enter →
   choose `/tmp/clones` → status "Cloning r…" → the main window on `/tmp/clones/r`. Clone again into
   the same folder: "already exists and is not empty", welcome stays. A private https repository
   uses the system credential helper; Coris asks for nothing.
7. **Agents** (US3): with `claude` on the login `PATH`, its row reads Found; rename it away and
   reopen Welcome: Not found and Install guide; the guide shows in the column; Back returns and,
   after reinstalling, reads Found.
8. **Runs nothing** (FR-007, SC-004): open a folder whose `.git/hooks` and build files would print
   or write something: nothing runs on open (existing test `opening_a_repository_runs_nothing_from_it`
   still passes); while the welcome screen shows, `ps` lists no agent process.
