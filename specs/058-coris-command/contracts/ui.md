# Contract: UI

Design: `screens/CommandLine.dc.html` @ `6b4f3c2`. Sizes and colors come from it;
this file fixes the ids, the states and what runs.

| Place | Element | Behavior |
|---|---|---|
| Palette, `>` | "Shell Command: Install 'coris' command in PATH" | `InstallCommand`; hidden in `Installed` and `ByInstaller` |
| | "Shell Command: Uninstall 'coris' command from PATH" | `UninstallCommand`; only in `Installed` |
| macOS Coris menu, after "Check for Updates…" | "Install Command Line Tool…" | `InstallCommand`; disabled in `Installed` and `ByInstaller` |
| Settings › General, after UPDATES AND PRIVACY | "COMMAND LINE · USER ONLY", id `command-line` | one row, hint and button by `LinkState` (`data-model.md`); read again when the page is shown and when the window is activated |
| Dialogs | cards 2 and 4 | `dialog.rs`; Escape is Cancel |
| Notifications | cards 3 and 4 | `toast.rs`, whose × stands for the cards' OK and Not now; an error stays until dismissed |
| File or comparison tab, under the tab bar | the waiting bar, id `waiting-bar` | "Close and continue" saves, then closes |

`InstallCommand` and `UninstallCommand` are global actions: they work from any
window, and with none (macOS) a welcome window opens first, as for Settings.
All file work runs off the main thread.

Bar text: "`<name>` is waiting for this tab" with `git commit`, `git merge`,
`git tag` or `git rebase`; else "A terminal is waiting for this tab". With two
commands on one tab the bar stays until both are gone.

Focus: a request from an agent opens its tab without moving the keyboard focus
and without bringing the window forward. Every other request does both.
