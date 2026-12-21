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

---

# Part C: quick pick and command center

## Automated

```sh
cargo test -p coris_workspace palette
cargo test -p coris_workspace nav
cargo test -p coris_workspace state
cargo test -p coris_ui palette
cargo test -p coris_ui terminals
```

Then run the full gates. Expected: every test passes, and `keymap_view` tests that pressed `TOGGLE_KEY` now use `FILES_KEY` (research R18).

## Visual

Take the main window shot and a shot with the quick pick open in each mode (add a `quick-pick=<files|commands|recent>` mode to the `shot` example). Compare them at 1440×900 with `Main.dc.html` (the command center) and `CommandPalette.dc.html` at `de6c5d2`, within 1 px. The sizes are in [contracts/ui.md](contracts/ui.md), Part C.

## By hand (`cargo run -p coris -- <workspace file with two git folders>`)

1. **The title bar.** It shows Back and Forward (both dimmed) and a 420 box reading "<name> (Workspace)". With no folder open (`009-welcome`), the box reads "No workspace open".
2. **Ctrl K** (⌘K) does nothing. **Ctrl P** (⌘P) opens the quick pick under the title bar, with no dimming. It shows seven mode rows with key caps, then the recent sessions and files, the first tagged "recently opened".
3. **Filtering.** Type part of a file name. The mode rows go away and the best match is first, shown as "<folder> · <path>". Enter opens it.
4. **Back and Forward.** Open a second file the same way, and then a session.
   - Ctrl Alt - (⌃- on macOS) goes back to the second file, then to the first. Forward is no longer dimmed.
   - Alt → (⌃⇧- on macOS) goes forward again.
5. **Commands.** Press **Ctrl Shift P**: the input holds `>`, and the command you ran last is first, tagged "recently used". Type "split" and run "View: Split Right".
   - Open Commands again and choose "View: Split Right" a second time. A warning says it is not available, and the quick pick stays open.
   - Press Backspace on `>`: Files mode, with the mode rows back.
6. **The other prefixes.**
   - `#` lists sessions only.
   - `%refund` then Enter opens the Search view with "refund" searched.
   - `?` lists the modes.
   - `@` with a file open shows "No matching results" until `019-lsp`.
7. **Recent mode.** Press **Ctrl R** (⌃R on macOS). The recent folders and workspaces are listed with their paths, the open one left out, the first tagged "folders & workspaces".
   - Point at a row and press ×: it leaves the list, and the folder is still on disk.
   - Ctrl+Enter (⌘↩) on another row opens it in a new window.
   - Enter on a third row, with an unsaved editor tab open, first asks about the unsaved tab, then replaces the workspace in this window.
8. **The terminal.**
   - On Linux, in a focused terminal running `bash`, Ctrl R starts bash's reverse search and Ctrl Shift - reaches the shell (readline's undo); neither moves the window.
   - On macOS, ⌃R reaches the shell.
9. **Closing.** A click anywhere outside the quick pick closes it, and focus returns where it was.
