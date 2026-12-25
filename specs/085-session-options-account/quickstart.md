# Quickstart: checking 085

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Core tests (`coris_agent`, `coris_workspace`)

Driver tests run over both protocol versions.

| Test | Proves |
|---|---|
| Choices go out as model, effort, others, and the prompt after the last answer | FR-003, R3 |
| A refused model, and a model that is gone: no prompt recorded, the message comes back with its attachments | US1.5, FR-022 |
| A change just before Send, and one before a queued message, is taken first | SC-003 |
| A resume that forgets the model: it is set again before the prompt | R4 |
| Boolean, list and unknown category; `is_faster`; long texts are cut | US2, FR-005 to 007 |
| Last known options survive a restart and hold no path | FR-002 |
| Account states, active accounts, unknown state; the update | US3.1, 3.2, 3.8 |
| After status, login and logout, no line of the log and no `Debug` text holds the address, name or organization | FR-010, SC-006 |
| Logout: sent once, its failure, version 1 and 2 | US3.6, 3.7 |
| Folders on new, load, resume and fork; a change waits for the turn and for tasks; Cancel; a failure keeps the old list | US4, FR-019 |
| Reads and writes in an added folder pass, a third folder and a link out of it are refused | FR-016, FR-022 |
| A stricter rule of an added folder holds, a looser one does not; trust taken away refuses at once | FR-015, FR-017 |
| `folders::check`: inside, around, twice, a link, a file | Edge Cases |
| `own_control`: each command, with text after it, offered by the agent | US5 |

## Window tests (`coris_ui`)

- Draft: pick a model and an effort, send; the record has both before the prompt. Not trusted: no
  agent starts and the last known list shows. Changing the agent and back keeps the choice.
- Model menu: a switch reaches the agent and the menu stays open; the rocket comes and goes; refused.
- Usage panel: the account; Log Out… with Cancel in focus sends nothing; Log Out reaches the agent
  once; "Log in" in the sidebar.
- Folders: add one with the trust question; Cancel adds nothing; disabled with several attempts.
- `/logout` as a message shows the line and its button.

## By hand, with the real agents

Use a scratch repository. Compare with `SessionOptions.dc.html`, cards 1 to 8.

1. New session with Claude Code on Haiku at low effort: ask which model it is.
2. On a model that has it, Fast mode on, then a model without it: the row and the rocket go.
3. Tell it a word, add a second folder, ask for the word and for a file in that folder. Review diff
   names the folder. Repeat with Codex.
4. Start a long command in the background, then add a folder: Coris waits and says so.
5. **This logs out the whole computer.** Log Out… for one agent, check `claude auth status` in a
   terminal, then Log In… again: the panel follows without a restart.
6. Quit, then search the database, the settings and the logs for the account's address: nothing.
