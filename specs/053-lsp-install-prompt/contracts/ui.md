# Contract: what the user sees

No design screen shows these yet. They follow the toasts of `Notifications.dc.html` and the status bar
menu and Settings page of `019`, and a screen will be requested in `../coris-design`
(`docs/DESIGN-SYNC.md`).

## The offer notification (one per package)

A keyed toast: each new state replaces the previous one in place. Element ids are
`lsp-offer-<package>`, `…-action` and `…-dismiss`.

| State | Text | Detail | Action | Leaves |
|---|---|---|---|---|
| Offer | `<Language> language support is not installed. Install it to get errors, hover and completion?` | — | **Install** | on ×, which closes the offer for this run |
| Needs Go | `Go language support needs Go. Install Go, then reopen the file.` | — | — | on ×, which closes the offer for this run |
| Installing | `Installing <Language>…` | `Downloading Node.js · 12 of 30 MB`, `Downloading · 8 of 40 MB` or `Installing packages…` | — | when the install ends; × hides it and the install goes on |
| Installed, the file's folder on, or no folder | `<Language> installed` | — | — | after 3 s |
| Installed, the file's folder off | `<Language> installed` | — | **Start for <folder>** (`019`'s Start, with its trust warning) | on × |
| Failed | `Couldn't install <Language>` | the reason | **Retry** | on × |

`<Language>` is the label of the file's server. For a JSON file, the vscode-langservers package says
`JSON`; HTML and CSS files say `HTML` and `CSS`.

## Status bar menu (`019` US1)

A folder row, or a server row inside it, also shows these states:

| When | Row text | Action |
|---|---|---|
| The folder has files of a known language whose package is missing, the language is not turned off, and downloads are on | `<Language> not installed` | **Install**: shows the offer again, even if it was closed |
| Installing | `Installing <Language>…` | — |
| Go missing | `Go needs the Go toolchain` | — |
| No build for this OS/arch | `<Language> has no build for this system` | — |
| Automatic downloads off | `<server> is not installed` | **Settings** (opens Settings › Language servers) |

A server row of a folder that is on says **Running** while it runs and **Idle** in the moment before the folder's
scan starts it (`019` Clarifications: a folder that is on starts the servers of all its languages) (the submenu says `Idle · starts once the folder is read`). **Stopped** is kept
for a server stopped for this run and for a folder that is off.

**Start Server** or **Restart Server** on a server that is not installed, and a folder's **Start**,
also show the offer of each such package, even if it was closed (or the Go message for gopls). They
install nothing until the user presses Install.

## Settings › Language servers (`019` US9, extended)

The page gets an **Installed** card under the folder cards: one row per package that is found.

| Column | Content |
|---|---|
| Name | package name, mono (`typescript-language-server`) |
| Language | `TypeScript` |
| Version | `4.3.4` |
| Size | `38 MB` for a copy Coris installed |
| Origin | `Installed by Coris`, `Found on PATH` or `Set in settings` |
| Action | **Uninstall** for a copy Coris installed; **Turn off** / **Turn on** everywhere (writes `lsp.servers.<name>.enabled` in the user's settings) |

Uninstall stops the package's running servers in every window and deletes the copy. Opening a
matching file brings the offer back.
