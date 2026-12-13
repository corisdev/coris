# Quickstart: Command palette

## Automated

```sh
cargo test -p coris_workspace palette
cargo test -p coris_project files
cargo test -p coris_ui palette
```

Then run the full gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.

## Visual

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> palette.png
```

Open the palette (Ctrl K) before taking the shot, or add a `palette=<query>` mode to the example. Compare the result with `screens/CommandPalette.dc.html` at 1440×900, within 1 px (SC-002); [contracts/ui.md](contracts/ui.md) lists the sizes.

## By hand (`cargo run -p coris -- <workspace with two git folders>`)

1. Press **Ctrl K** (⌘K on macOS). The palette opens 96 from the top on a dimmed window, with the input focused and an empty list (no recents yet).
2. Type part of a file name that exists in the second folder. Its row shows that folder in the kind column and the parent directory on the right. Press **Enter**: the file opens in the editor and the palette closes.
3. Press Ctrl K again with an empty query. The file you just opened is listed under FILES.
4. Type `>set`: only COMMANDS remains, with "Open settings · Ctrl ,". Press Enter and Settings opens.
5. Press **Ctrl Shift P** (⌘⇧P on macOS). The palette opens reading `>`, listing every available command. Press Ctrl Shift P again: the palette stays open and the query is `>` again.
6. Type `@x`: "Nothing matches", because no language server runs yet (`019-lsp`).
7. With two fake-agent sessions, type part of one's title and press Enter. That session is selected and its chat shows.
8. Click the command field in the title bar to open the palette, then click the backdrop: it closes and focus is back where it was.
9. On Linux, focus a terminal running `bash`, type text, and press Ctrl K. Bash kills the line and the palette does not open; Ctrl Shift P does not open it either.
10. In a large folder (for example a checkout of the Linux kernel), type quickly. Typing never stalls, and results update as the walk proceeds (SC-004).
11. Quit and reopen the workspace. With an empty query, the palette still lists the recent items.
