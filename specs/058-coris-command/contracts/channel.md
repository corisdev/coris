# Contract: command ↔ running Coris

`<user data folder>/run/coris.sock`, a Unix stream socket in a folder of mode
0700. UTF-8 JSON, one object per line, at most 1 MiB a line. One request per
connection.

## Request (command → Coris)

```json
{"protocol":1,"targets":[{"file":{"path":{"Unix":[47,97]},"line":42,"column":null}}],"window":"auto","diff":false,"wait":true,"origin":null}
```

Fields: `data-model.md`, `OpenRequest`. Unknown fields are ignored. Another
`protocol`: the answer is `failed` with the "restart it" text.

## Answers (Coris → command)

| Object | Meaning | The command |
|---|---|---|
| `{"held":true}` | the quit questions are up | stops the 10 s limit, keeps reading |
| `{"accepted":{"message":null}}` | done, or the user has been asked | prints `message`; exits 0, or keeps reading with `wait` |
| `{"done":true}` | the last waited tab closed, or a normal quit | exits 0 |
| `{"failed":{"reason":"…"}}` | nothing was done | prints it, exits 1 |

- End of the connection before `accepted`: the command starts over, once.
- End after `accepted` with `wait`, before `done`: exit 1.
- End seen by Coris: the command is gone; its bars go away.
- `accepted` for `-r` comes when the window's questions are shown, not answered.
- With `wait`, a file the editor refuses is `failed`; without it, `accepted`, and
  the window shows the editor's message.
- A line Coris cannot read, or none within 5 s: it closes the connection.

## What a request can do

Only the steps of `route`. It cannot run a program, trust a folder, start a
session, answer a question or read anything back but the texts above (FR-007).
