# Contract: wire

What is read of a tool call besides what is read today. Types of the protocol stay in `acp`.

| From | Becomes |
|---|---|
| `content[].content` of type `image` with data | `pictures`, no line in `output` |
| the same with an address and no data | the line `[image: <address>]` |
| no `content`, `rawOutput.result.content[]` of type `text`, `image` | `output`, `pictures` |
| no `content`, `rawOutput.error.message` | `output` |
| `name` = `mcp__<server>__<tool>` and `rawInput` | `mcp`, `detail` from the input |
| `rawInput` = `{server, tool, arguments}` | `mcp`, `detail` from `arguments` |

An update without these fields changes nothing. An update whose input is `{}` keeps the `detail` known.

Nothing new is sent. The request is an ordinary message.
