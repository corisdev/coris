# Quickstart: Side chat

## Automated

```sh
cargo test -p coris_agent side          # side_mode, fork without cursor, read-only refusals, close and delete
cargo test -p coris_ui --lib side_chat  # entry points, width, Insert, close confirmation, Keep
```

## By hand (Claude Code adapter installed)

1. Open a folder, start a Claude Code session with a task that runs a while.
2. While it runs, select a sentence in its reply → right-click → "Ask in a Side Chat". The panel opens
   on the right with the quote; ask "Why?". The main turn keeps streaming; its transcript gains nothing.
3. Ask the side chat to edit a file: its card reads "Refused: the side chat is read only".
4. Press Insert on an answer: it lands as a quote in the main draft; nothing is sent.
5. Press ×: "Close the side chat?" → Close. The fork is gone from Session History.
6. Open another side chat (Ctrl Shift ; or ⌘⇧;), ask, choose Keep as a session: "Side: <question>"
   appears in the sidebar under the folder and can edit with permission cards.
7. With an agent offering only modes that skip permissions, the button, the menu item and the
   command are absent (contracts/ui.md).
