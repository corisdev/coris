# Quickstart: Suggested next message (059)

## Automated checks

```sh
cargo test -p coris_settings chat            # default on, user only, ignored in a workspace file
cargo test -p coris_agent suggestion         # NextMessage table (FR-007), one_line, arrive/spend/dismiss
cargo test -p coris_agent acp                # update parsing (contract table), capability, _meta false
cargo test -p coris_agent driver             # SessionEvent::Suggestion; child and replay dropped; side fork false
cargo test -p coris_ui suggest               # window tests below
```

Window tests (`coris_ui`, fake agent with `Step::suggest`):

| Scenario | Expect |
|---|---|
| US1.1–1.2 | after the turn, the grey line and the "Tab" key; Tab puts the text in, cursor at the end, nothing sent |
| US1.3 | a click on the key does the same and focuses the composer |
| US1.5 | Enter in the empty composer sends nothing |
| US1.6 | undo after Tab empties the composer; the line is back |
| US1.8 | with an attachment the line shows; Tab keeps the chip |
| US2.1–2.3 | typing hides it, deleting brings it back, Esc dismisses until the next suggestion |
| US2.4–2.6 | without a suggestion Tab is unchanged; Shift Tab switches the mode and keeps it; "/" opens the menu |
| US3.1–3.6 | gone after Send, during a turn, with a queue, while a request waits, after a withdrawal, after Clear |
| US3.8 | two sessions keep their own |
| US4.1, 4.6 | the "CHAT · USER ONLY" section and its locked state at Workspace and folder scopes |
| US4.2–4.3 | off hides it at once; a session opened while off carries `promptSuggestions: false` |
| FR-009 | a side chat's fork carries `false` and shows no line |

Then the gates:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Manual walk-through (real Claude Code)

1. `cargo run -p coris`, open a trusted folder, start a Claude Code session, send two messages.
   After the second turn a grey suggestion with a "Tab" key appears; the composer does not grow.
2. Tab, edit, Enter: the edited text is sent. Undo before sending brings the suggestion back.
3. Type a letter, delete it, press Esc: hidden, back, gone until the next turn.
4. Switch to plan mode and run a turn: no suggestion and no message about it.
5. Open a side chat: its composer never shows one.
6. Settings › General › Chat: turn "Suggest the next message" off. The line disappears in every
   window. Start a new session and run a turn: none. In the protocol log the `session/new` carries
   `"promptSuggestions": false`.
7. Compare steps 1, 3 and a narrow Split view with `screens/PromptSuggestions.dc.html`
   (cards 1, 3, 5) at `02430e5`, and Settings › General with `screens/SettingsGeneral.dc.html`.
   The `shot` example has no session with a suggestion, so this check is done in the running app.
