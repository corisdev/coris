# Contract: what the window shows and does (069)

Layout, sizes and colors come from `screens/PlanReview.dc.html` @ `ad6d444`; tokens go to
`crates/coris_ui/src/theme.rs`. The ids are for window tests.

## The card in the chat

| State | Shows | Ids |
|---|---|---|
| Waiting | orange card: title, "Plan" or "Plan <n>", Open in a tab, Copy as Markdown; change line with "Show changes"; the plan, cut at 12 lines; "Show all · <n> lines"; buttons | `plan-<ix>`, `plan-open-<ix>`, `plan-copy-<ix>`, `plan-changes-<ix>`, `plan-all-<ix>`, `plan-approve-<ix>`, `plan-menu-<ix>`, `plan-keep-<ix>` |
| Waiting, with drafts | also "<n> comments not sent" | `plan-drafts-<ix>` |
| Shown | grey card, folded: title, "Plan", Open, Copy, "Show all" | as above, no buttons |
| Answered | one line with Open | `plan-line-<ix>`, `plan-open-<ix>` |

"Show less" and "Hide changes" undo their link. Without a difference to the plan before it there is no
change line. An answered line without sent comments leaves the number out. Buttons wrap in a narrow chat.

## Answering

| Act | When | Result |
|---|---|---|
| Main button; Ctrl Enter in the empty composer | a plan waits | the most careful choice |
| Menu item | a plan waits | that choice |
| – with drafts on the plan | | asks "Approve without sending <n> comments?" first |
| – a choice after which nothing asks | | destructive confirmation first, every time; one dialog when both apply |
| "Keep planning"; Esc in the empty composer | a plan waits | refused, nothing sent, composer focused, drafts kept |
| Send from the composer (also with Alt Enter) | a plan waits | refused, then the message, with the plan's drafts before its text |
| "Send and keep planning" | the tab, with drafts | refused, then the comments |
| Enter, 1–9 in the empty composer | a plan waits | nothing |

Every waiting request of kind `Plan` follows this table, also one drawn as a permission card: without
a plan, or from a sub-agent.

- Ctrl Enter with text keeps its meaning: send and follow. With an empty composer and a waiting plan
  it does not turn following on.
- A confirmation closes without an answer when the request no longer waits.
- While the newest plan is refused or not answered and has drafts, the bar stays and its button reads
  "Send": the comments go as an ordinary message.

## The tab

- Icon and plan title. Moves, splits and closes as a diff tab. Opening a plan that has a tab selects
  it.
- Waiting: the buttons are in the chat only; the bar at the foot (`plan-bar`) shows with drafts:
  "<n> comments", Discard (asks first), "Send and keep planning".
- A part under the pointer shows the comment button (`plan-comment-<part>`); the field has Cancel and
  Comment.
- Answered: read-only, with the sent comments under their parts. No part can be
  commented and a draft has only Delete; the drafts of the newest plan can still be sent (above).
- The next plan of the round takes the place of the one in a tab opened while it waited. A comment
  being typed is kept as a draft on the earlier plan.

## Elsewhere

| Place | Text |
|---|---|
| Session row chip | "Plan" instead of "Approve"; the pill's tooltip says "a plan" |
| Dialog, session not on screen | "<agent> has a plan"; session, folder, plan title; Later, "Read plan" |
| – request without a plan, or from a sub-agent | the request's title; Later, "Open session" |
| Notification | "<agent> has a plan"; the session's title; Open only |
| Pill, "Read plan", Open | selects the session and scrolls to the card |
| Copy transcript, Export | the plan's text under "## Plan", then its answer |

Enter in the dialog only opens the session, never answers.
