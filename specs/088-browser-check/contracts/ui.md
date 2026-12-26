# Contract: interface

## Chip (design card 1)

| State | Wide | Narrow |
|---|---|---|
| Not listening | `web · starting…` `Stop` | the same |
| Listening | `web :5173 ↗` `Check in Browser` `Stop` | `web :5173 ↗` `▾` |
| Several | `web :5173 +1` `▾` | the same |

`▾` also stands in the wide form when the folder has a command that does not run, as the menu starts it. Menu: for each running command
"Open in Your Browser" (`:5173`), "Check in Browser" ("by the agent"), "Stop"; then the commands that do not run, those of other working
copies, "Edit run commands…". With several running each group has the command's name above it. The name is cut at its end, the port never. The chip
is narrow when the wide one would leave the title less than 160 px.

Ids: `run-open`, `run-check`, `run-stop`, `run-more`; in the menu `run-menu-open-<port>`, `run-menu-check-<port>`,
`run-menu-stop-<port>`. Tab goes through them, Enter presses, Esc closes.

## Over the message box (cards 3, 9)

One of: the card "The agent has no browser" (`check-offer`), its list (`check-choose`), "not trusted" (`check-untrusted`), "failed to
start" (`check-failed`), "web is not running" with Run (`check-stopped`), "web has stopped" with Show Output and Run Again
(`check-ended`), "localhost:5173 does not answer" with Show Output and Open in Your Browser (`check-silent`). None is modal. Esc closes the card. The lines have an ×
(`check-dismiss`), but "web is not running" goes only with the request or the start of the app.

## Add server (cards 4, 5)

Composer: a third type "Browser" (`mcp-add-browser`) that fills Name and Command; "Trust and add" closes the form and gives the keys back
to the message box. Settings: the first of the types. With one installed the row in Settings reads `Installed as "browser" · User` and opens
it; the composer's form has that line with "Show" (`mcp-add-installed`, `mcp-add-show`) in place of its fields. The trust dialog has one more line for a browser, and in yellow the warning of
`browser::warning`.

## Pictures (cards 7, 10, 11)

Under the call's row, also while its group is closed: rounded, 1 px border, at its own size but no wider than the chat, at most 320 px high with
"Show all" (`picture-all-<entry>-<n>`). A click (`picture-<entry>-<n>`) opens it over the window, fitted; Esc or a click closes it. Its
room is kept from the start, so nothing jumps when it is decoded.
