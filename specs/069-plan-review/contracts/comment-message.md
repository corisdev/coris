# Contract: the message with plan comments (FR-008)

"Send and keep planning" sends one ordinary user message, built by `PlanComments::message`. It holds
the quotes and the comments and nothing else: no preamble, no instruction, no step number.

- One block per draft, ordered by the place of the part in the plan, then by when it was written.
- A block is the quote as a Markdown block quote (every line starts with `> `, an empty one is `>`),
  a blank line, then the comment as typed, trimmed.
- Blocks are separated by a blank line. No newline at the end.
- A quoted code block keeps its fences inside the block quote.

```text
> Check the amount against what is left to refund

Return 422 when it is too high, not 400.

> Call the payment provider in a new module

Keep it in orders.rs, one function is enough.
```

With a message typed in the composer (US4.7), the comments come first, then a blank line, then the
typed text. Attachments and mentions stay with the message.

A message typed without drafts is sent unchanged (US3.1).
