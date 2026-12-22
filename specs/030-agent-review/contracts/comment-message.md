# Contract: the comments message (FR-007)

"Send to <agent>" sends one ordinary user message, built by `Comments::message()`. Its text is
plain Markdown and holds nothing but the comments: no preamble, no instructions. It is shown in
the chat like any message the user types.

## Format

- One block per comment.
- Blocks are ordered by path, then side (`New` before `Old`), then first line.
- Blocks are separated by one blank line.
- The message ends without a trailing newline.

````text
<path>:<where>
```<lang>
<quote>
```
<text>
````

| Part | Value |
|---|---|
| `<path>` | Relative to the session's working directory, with `/` separators on every platform. |
| `<where>` | One of: `line <n>`, `lines <a>–<b>` (en dash), `removed line <n>`, `removed lines <a>–<b>`. Line numbers are 1-based. Removed lines are numbered in the old file. |
| `<lang>` | The file's extension (`rs`, `ts`, …), or empty when there is none. |
| `<quote>` | The quoted code exactly as stored, without the final line ending. When the quote contains a run of three or more backticks, the fence is lengthened to one backtick more than its longest run. |
| `<text>` | The comment as typed, trimmed. |

## Example

Two comments on `src/orders.rs`, sent as one message:

````text
src/orders.rs:line 42
```rs
let total = items.iter().map(|i| i.price).sum();
```
Use checked_add here; prices can overflow.

src/orders.rs:lines 44–46
```rs
if total > LIMIT {
    return Err(Error::Limit);
}
```
Return the limit in the error so the caller can show it.
````

## Tests (unit, `comments.rs`)

- One and several comments; the order of files and lines.
- Each `<where>` form.
- A quote containing a code fence.
- A path in a subfolder.
- Nothing is emitted when there is no draft.
