# Contract: interface

From `screens/SplitWork.dc.html`; sizes and colors are tokens of `theme`.

## The card (cards 1, 2, 8, 11)

In the lead's chat, in the frame of the cards of `089`.

- "Claude Code wants to split this work into 3 sessions" (bold), the reason.
- Each part: number, title, agent chip with a menu, "Remove this part" (×); the branch; the whole prompt in a sunken box. A press or Enter on the prompt
  makes it a text field, Esc or leaving keeps the edit. A removed part: its title struck through, "Removed", "Undo".
- A problem under its part in `DANGER`: "Local agent is not signed in. Choose another agent or remove this part."; ends with "is not installed" or
  "cannot chat" for the others. The agent menu shows those that cannot be taken in `SUBTLE` with the reason.
- "Mode" with a chip (a menu when the folder allows more than one), "from `4e1c9a2` on `main`".
- "4 uncommitted files are not in these sessions." in `WARNING`; 1: "1 uncommitted file is not in these sessions."
- "Each runs in its own worktree and uses the plan of its agent. When all are done, their results come back here and start a turn."
- "Start 3 Sessions" / "Start 1 Session", "Deny". Parts scroll above a set height; the lines under them and the buttons stay in view.

Ids: `split-title-<n>`, `split-agent-<n>`, `split-agent-<n>-<agent>`, `split-remove-<n>`, `split-undo-<n>`, `split-prompt-<n>`, `split-mode`,
`split-start`, `call-deny`. Tab goes through them in this order; Delete on a part's prompt box, agent or × removes it; Enter decides nothing in the
first 500 ms. The card does not take the focus.

## Steps

| Title | Note |
|---|---|
| Started 2 sessions | You changed the prompt of “Refund endpoint”, gave “Refund button” to Codex and removed “Refund docs”. The agent was told. |
| Wanted to split the work into 3 sessions | You denied it. The agent was told and goes on alone. |
| 〃 | The agent stopped waiting before you answered. Nothing was started. |
| 〃 | Coris was closed before you answered. Nothing was started. |
| 〃 | Not possible: 2 to 4 parts. / “Refund docs” still works. / this folder is not a git repository. |

In a session that is not shown, a dialog: "Claude Code wants to split its work into 3 sessions", Open session. It has no button that starts.

## Sessions (cards 3, 10)

- The lead: "▾", its title, "Claude Code · 3 parts"; folded "▸" and "· 1 done"; on the right "1 needs you" when a part does. The parts follow, indented, in
  their order, with branch and change; right: "Done · 4m", "needs you", time, "Stopped", "Failed".
- Setting up: "Setting up the worktree · step 2 of 3". Not started: "Not started: <reason>" with "Try Again".
- Folded, the selected part stays. The fold is kept as that of a folder is.

Ids: `split-fold-<id>`, `split-try-<n>`, `split-needs-<id>`.

## Over the message box (cards 4, 10)

"3 parts · 1 done, 1 working, 1 needs you", "Send Results Now", "Stop All Parts". A press on the words opens the list: state, title, words ("Done", "Wants to
run a command", "Working · 2m", "Stopped"), "Open". "Send Results Now" shows while a part that is over was not sent; "Stop All Parts" while one is not over.
The line goes when neither does. Ids: `split-line`, `split-send`, `split-stop`, `split-open-<n>`.

## A part (card 5)

At its first message: "Part 2 of 3 of “Refunds for shop-platform”" (a link), and the prompt as "Prompt by Claude Code, started by you" with the time, not as a
bubble. Ids: `part-of`, `part-prompt`.

## Results (cards 6, 7)

- "Results of 3 parts", "Results of 2 of 3 parts · sent by you", the time. Each part: state, title (a link), "Codex · Done"; "`branch` · +44 −6 · 2 files" or
  "No changes"; the answer; "1 file is not committed"; "Review Changes". "Shortened for the message" with "Whole answer".
- "`order.ts` was changed by “Refund endpoint” and “Refund button”."
- "Refund docs still works. Its result will not come by itself."
- In the queue: "Results of 3 parts", "After this turn", Remove; no edit, no steer.

Ids: `results-<ix>`, `results-<ix>-open-<n>`, `results-<ix>-review-<n>`, `results-<ix>-whole-<n>`.

## Commands

"Send Results Now", "Stop All Parts", "Archive Parts…": the "⋯" menu of the lead, its row's menu in Sessions, the Session menu, the palette; each only when it does something.

## Archive Parts… (card 9)

"Archive the 3 parts?", "Their transcripts stay under Done. Tick what to remove as well.", one tick for each part: "Refund endpoint: worktree and branch" /
"agent/refund-api is merged into main · 412 MB"; "Refund button: worktree" / "… is not merged, the branch stays · 398 MB"; not ticked with uncommitted files:
"1 uncommitted file would be lost · 396 MB". A part at work: "It is working. The turn is stopped." "Cancel", "Archive 3 Parts".

Archiving a lead with parts at work asks first (closing it does not: the results wait there): "2 parts still work." "They go on as sessions of their own. Their results have nowhere to go."

## Settings and the menu

Permissions: "Split work into sessions", "shows every part first", Ask or Deny. Auto: "Messages to a session, archiving and splitting work still ask."
In "⋯" of an agent without the tools: the note of `089` and "This agent cannot propose a split. It can still do a part."
