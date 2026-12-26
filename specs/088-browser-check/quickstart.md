# Quickstart: Browser check

## Core

```sh
cargo test -p coris_agent --features test-support pictures browser
cargo test -p coris_project worktree_config
cargo test -p coris_workspace state
```

| Proves | Where |
|---|---|
| Limits, kinds, broken data, the oldest dropped, saved and read again, not in `Debug` | `pictures`, `saved` |
| Both agents' ways to hand a picture over (`contracts/wire.md`) | `acp`, `driver` |
| The request: empty, with a draft, twice, changed by hand | `mcp::browser` |
| Each row of the offer; each option and variable of the warning | `mcp::browser` |
| A port on `127.0.0.1` and on `::1` | `worktree_config` |

## Window

`cargo test -p coris_ui browser_check` covers FR-013: the wide and the narrow chip, the request with and without a draft, the offer with
each answer, a picture in the chat, a stopped app.

## With a real agent

Uses the plan of whoever runs it, and Chrome:

```sh
CORIS_RECORD_ADAPTER=<path of claude-agent-acp> cargo test -p coris_agent --features test-support \
  --test acp_versions a_tools_picture_comes_over -- --ignored
```

## By hand

1. A folder with `[run] web = "npx vite --port $PORT"`. Run: the chip says "starting…", then the port and "Check in Browser".
2. Press it: the card. "Add Browser…", "Trust and add", "Reload session", Enter. The window opens, the chat shows the picture.
3. The same with Codex (SC-004; the only check of R1's second row).
4. End the app during a turn; press the check without an app; use `--extension` in the command.

## Screenshots

`cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> browser[=menu|narrow|starting|offer|choose|add|trust|untrusted|failed|stopped|ended|silent]`
against `screens/BrowserCheck.dc.html`.
