# Contract: draft sessions and prompts

How Coris talks to the agent for a draft. ACP types stay in `coris_agent::acp`. This describes the
messages, not the Rust API.

## Session

1. The adapter process is the agent's shared process; `ensure_process` starts it if needed.
2. `session/new` runs with `cwd` set to the repository's root and the window's MCP launch list.
   Its `_meta.claudeCode.options.promptSuggestions` is `false`.
3. After the response, when `SessionModes::side_mode()` returns `Set(id)`, Coris sends
   `session/set_mode` with `id`. For Claude Code this is `plan`.
4. Coris sends `session/prompt` with one text block, as below.
5. While the turn runs:
   - `fs/write_text_file` gets the error "Refused: this session is read only".
   - `session/request_permission` gets the agent's reject option, or `cancelled` when there is
     none.
   - `elicitation/create` is declined.
   - No card, toast or notification is shown.
6. When the turn ends, or on Stop, Escape, or a user edit in the commit box (a field edit in the
   pull request dialog only stops the draft for that field), Coris sends `session/cancel` if the
   turn is still running. It then sends `session/close`, and `session/delete` when the agent
   offers it. The session is never loaded again or listed.

The agent's default model and effort are used (Out of scope).

## Commit message prompt

```text
Write a git commit message for the changes below, in the style of this repository's recent
commits. Reply with only the commit message: no preamble, no code fence, no explanation.

Recent commit subjects, newest first:
<subject 1>
…
<subject ≤20>                       (section left out when there are none)

Changed files (<n>, <staged|all uncommitted>):
<path>
…

The diff below was cut at 16,000 bytes; the file list above is complete.   (only when cut)

<patch>
```

## Pull request prompt

```text
Write a pull request title and description for merging <head> into <base>. Reply with the title on
the first line, a blank line, then the description in Markdown. No preamble, no code fence.

Use this pull request template as the outline of the description, keeping its headings:   (only with a template)
<template>

Commits (oldest first):
- <summary>
  <body, indented>                   (when present)
…
(and <more> more commits)            (only when capped)

Changed files (<n>):
<path>
…

The diff below was cut at 16,000 bytes; the file list above is complete.   (only when cut)

<patch>
```

## What is never sent

These are checked by tests, SC-005:

- remote URLs
- the user's name or email
- credential helper output
- environment variables
- any file outside the diff and the template
