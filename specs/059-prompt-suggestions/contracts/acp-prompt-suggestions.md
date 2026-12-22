# Contract: prompt suggestions over ACP (059)

What Coris sends and accepts. ACP marks this part unstable; `acp.rs` is the only file that
knows its shape (constitution V).

## `initialize` (client → agent)

Only when `chat.suggest_next` is on as the process starts (research R2):

```json
{
  "clientCapabilities": {
    "session": {
      "compaction": {},
      "cursors": {},
      "promptSuggestions": {}
    }
  }
}
```

`{}` means: text and `resource_link` blocks, no image, audio or embedded resource. The other
capabilities are unchanged and elided here.

## Session requests (client → agent)

`session/new`, `session/load`, `session/resume`, `session/fork`, and the `session/new` of Clear,
when the setting is off at that moment, and always for a side chat's fork:

```json
{
  "_meta": {
    "claudeCode": {
      "emitRawSDKMessages": [{ "type": "system", "subtype": "init" }],
      "options": { "promptSuggestions": false }
    }
  }
}
```

`options` is merged with `disallowedTools` when there is one (`051`). When the setting is on,
the key is absent: Coris never sends `true`, so Claude Code's own setting
(`promptSuggestionEnabled`) and environment can still turn it off (US4.7).

## `session/update` (agent → client)

```json
{
  "sessionId": "…",
  "update": {
    "sessionUpdate": "prompt_suggestions_update",
    "suggestions": [
      { "prompt": [{ "type": "text", "text": "Add a test for a refund larger than the order total" }] }
    ]
  }
}
```

How Coris reads it (research R3):

| Update | Result |
|---|---|
| `suggestions: []` | withdrawal |
| first suggestion has only `text` blocks, non-blank when joined | that text |
| first suggestion has a `resource_link`; the second is plain text | the second's text |
| no suggestion is plain text, or the text is blank | withdrawal |
| an item that does not parse | skipped (the schema's `VecSkipError`) |
| the update on a child session, or during a `session/load` replay | dropped |

Coris never sends a suggestion's `prompt` unchanged: the text goes into the composer, and only
what the user sends is sent, as any message (FR-003).
