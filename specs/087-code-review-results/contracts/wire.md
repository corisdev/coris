# Contract: the agent's list on the wire (087)

Seen with `claude-agent-acp` 0.119.2 on 2026-12-26. Only `coris_agent::acp` and `findings::read` know these names.

| Step | ACP 1 | ACP 2 |
|---|---|---|
| Begins | `tool_call`, `name` and `_meta.claudeCode.toolName` = `ReportFindings`, `rawInput: {}`, title "Report findings: none found" | `tool_call_update` with `name`, `rawInput: {}`, the same title |
| Input grows | `tool_call_update`, `rawInput: {"level": "medium"}`, tool in `_meta` | the same, **no name** |
| Input is whole | `rawInput: {"level", "findings": […]}`, title "Report 4 findings" | the same, no name |
| Ends | `status: completed`, no `rawInput` | the same |

One entry:

```json
{
  "file": "src/orders.py", "line": 9,
  "summary": "An order can be refunded more than was paid. … Fix: …",
  "short_summary": "refund ignores earlier refunds",
  "failure_scenario": "payments=[100], refund(order, 100) twice: both pass",
  "severity": "important", "category": "correctness"
}
```

| Field | Values | Used |
|---|---|---|
| `file`, `summary` | always there | yes |
| `line` | from 1; may be missing | yes |
| `short_summary` | up to 60 characters; may be missing | title of the row, else the first sentence of `summary` |
| `failure_scenario` | | "WHEN IT GOES WRONG" |
| `severity` | `important`, `nit`, `pre_existing`; may be missing | level |
| `outcome` | `fixed`, `skipped`, `no_change_needed`; only after `--fix` | state |
| `category`, `verdict`, `branch` | | no |

## What a fix sends

One finding:

```text
Fix this finding of the code review.

src/orders.py:9 — refund ignores earlier refunds

<summary>

When it goes wrong: <failure_scenario>
```

Several: "Fix these 2 findings of the code review." and the blocks numbered. The place is where the line is now. When it moved, is
gone or is unclear, or its file differs since the review, the block ends with "The code has changed since the review."
Without a line, the file only. Texts go out as the agent wrote them, up to the limit of the data model.
