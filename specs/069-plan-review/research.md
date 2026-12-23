# Research: Plan review (069)

Each entry: the decision, why, and what else was weighed. Adapter facts were read in the installed
JavaScript of `claude-agent-acp` 0.117.1 and 0.119.0 (their code for this is the same) and
`codex-acp` 2.14.1. Component facts were read in `gpui-base` and `gpui-component` 0.13.0. Both
agents were then run on 2026-12-23 (Claude Code 0.119.0, Codex 2.14.1; quickstart §1) and behaved as
read, but for the order of Claude Code's choices.

## R0. What the agents send

| | Claude Code | Codex |
|---|---|---|
| Request | `session/request_permission`, tool call of kind `switch_mode`, title "Approve Plan" | the same, title "Implement this plan?" |
| Plan | `rawInput.plan`, also as the call's text content | `rawInput.plan` |
| Choices (the order varies: 0.119.0 sent `exit-plan-default` first) | `exit-plan-auto` and `exit-plan-bypass` (those the session has; bypass first if it was on before), or else `exit-plan-accept-edits`; then `exit-plan-default` "Yes, manually approve edits"; then `reject` | `implement_plan`; then `revise_plan` (refuses) |
| After approval | reports the new mode, goes on in the same turn | leaves its plan mode, goes on in the same turn |
| After refusal | the turn ends as **cancelled** | the turn ends **normally** |

Three facts the spec did not have:

- **The plan also comes as text.** A client that does not announce the `plan` capability gets
  Codex's plan as an ordinary message *and* in the request. A client that announces it gets
  `plan_update` of type `markdown` (Codex: while it writes, then the request; Claude Code: only
  after the approval, id `plan-mode`).
- **Another request has the same kind.** Claude Code's EnterPlanMode ("Yes, enter plan mode" / "No,
  start implementing now") is also `switch_mode`, with no plan.
- With the capability, the to-do list comes as `plan_update` of type `items` and goes with
  `plan_removed`, which carries an id. Coris ignores the id today and clears the to-do list.

## R1. What is a plan request

**Decision.** A permission request whose tool call is of kind `switch_mode` gets the new
`PermissionKind::Plan`, checked before the "has a diff" rule. Its text is `rawInput.plan`, else the
text content of the call. With text that is not blank it becomes a plan entry (R2). Without, it
stays an `Entry::Permission` with the careful main button, no keys for approval and no "Allow once"
anywhere.

**Why.** It is what the agent says about the request (FR-007), and both built-in agents send it.
Treating every `switch_mode` request carefully costs one click for EnterPlanMode. Telling the two
apart would need the tool's name.

**Settings.** `Policy::decide` handles `Plan` as `Other`: never allowed by a rule or a mode, refused
only when every action is Deny. A read-only session refuses it, as today. A request Coris refuses
stays an `Entry::Permission` with its reason, and so does one from a sub-agent (`049`). The careful
button, the keys and the missing "Allow once" follow the kind `Plan`, not the entry, so they hold for
a sub-agent's request too, with or without text.

## R2. One entry for a plan

**Decision.** A new `Entry::PlanReview(Box<PlanReview>)` holds the text and, if the agent asked, the
`PermissionRequest`. The state is worked out from the request, not stored a second time
([data-model.md](./data-model.md)). `Entry::request()` returns the request of either entry, and
`pending_permissions`, `oldest_pending`, `permission(id)`, `cancel` and the driver's replacement use
it, so the session state, the counter and `decide` work without a second path.

**Why.** The text and the request must become one card in either order (US6.2), and a plan without a
request is not a permission.

**Alternatives.** A `plan` field on `PermissionRequest`: no place for a plan nobody asks about.
Putting it in `Entry::Plan`: that is the to-do list, which must not change (FR-013).

**The tool call** of a plan request would repeat the plan as its output. The chat does not draw a
call that a plan entry names.

## R3. Announcing `plan`, and matching text with request

**Decision.** Announce `ClientCapabilities::plan`. It is in the stable part of the pinned schema, so
no feature flag or version changes. In `Conversation`:

- *Text* `(id, text)`: if the newest plan has the same text (trimmed), it only takes the id; else if
  a plan with this id was never asked about, its text is replaced; else a new plan is added.
- *Request* with text: if the newest plan was never asked about and has the same text, the request
  joins it; else a new plan is added. A plan still waiting is ended first, unanswered.
- *Removed* `(id)`: a plan entry with this id stays, since the user may still want to read it. Any
  other id clears the to-do list, as today.

**Why.** Without the capability US6.2 cannot be met for Codex: its plan would be an agent message.
Matching by text is needed because the two carry different ids. Only the newest plan is compared, so
an old plan with the same words is not revived.

**Checked for the to-do list.** Sub-agents' lists have their own id only when child sessions are
off. Coris has them on (`049`), so they arrive on the child session and are dropped, as today.

## R4. How careful a choice is

**Decision.** `plan::care(option)` reads the words of the option's id and label:

| Care | Words | Coris's label |
|---|---|---|
| `AsksEdits` | `manually`, or `ask`/`asks` with `for`, `before` or `each`; kind `AllowOnce` only | Approve, ask for edits |
| `AcceptsEdits` | `accept` with `edit`/`edits` | Approve, accept edits |
| `Alone` | `auto` | Approve and use Auto |
| `AsksNothing` | what `ModeChoice::skips` knows, `dangerously`, or `full` with `access` | Approve and bypass permissions… |
| `Unknown` | anything else, or an `AsksEdits` match with a negation (`don't`, `never`, `without`, `no`) | the agent's text |

Rows are tried in this order: `AsksNothing`, `AcceptsEdits`, `Alone`, `AsksEdits`, `Unknown`. A less
careful match wins, except that `AcceptsEdits` comes before `Alone`, because "auto-accept edits" has
both words. The main button is the first in the order of FR-004; equal ones
keep the agent's order. A single allowing choice reads "Approve".

**Why.** ACP has no field for this. The option kind does not say it: Claude Code marks both auto and
bypass `allow_always`, and Codex's only choice is `allow_once` and goes on in whatever mode is set. A
wrong guess must err towards less careful, since that only moves a choice down the menu or asks once
more.

**Alternatives.** A table of the two adapters' option ids: breaks FR-016. Comparing with the
session's modes: the ids differ (`exit-plan-auto`, `auto`).

## R5. Asking for changes

**Decision.** `AgentSessions::ask_for_changes(id, message, steer)`: put the message at the head of the queue
with `MessageQueue::push_next`, then refuse the request. A row pushed so has `next: true`, and
`after_turn` hands it out first, whatever the outcome and also when paused. The other rows behave as
in `028`: after Claude Code's cancelled turn they are paused, after Codex's normal end they go on.

The row is queued before the answer is sent, so a turn that ends at once cannot miss it. The same is
done while the turn is still ending after "Keep planning".

If the agent refuses the message, the row goes back to waiting as an ordinary one (`next` is cleared),
first in a paused queue. It must not keep `next`: the failed turn ends too, and would hand it out
again without end. After a restart the row is the first of a paused queue as well.

**Only the composer and the plan's own bar do this.** A message from elsewhere (review comments of
`030`) joins the queue as it does today.

**Refusing without a refusing choice.** `AgentProcess::decide` takes `Option<String>`; `None` answers
Cancelled. `answered_at` tells it from a request that ended unanswered.

**"Stopped by you".** Claude Code's cancelled turn would add that notice. The driver leaves it out
when the turn's plan was refused and the user did not press Stop; the outcome stays Stopped.

**Outside a turn.** A request can be answered with no prompt or remote turn running (a background
task of the agent). No turn end would follow, so after a refused plan the driver sends `TurnEnded(Stopped)` itself.

**Remote turns.** `Done::RemoteQuiet` ends a turn started elsewhere after 120 s of silence and so
withdraws its requests. Reading a plan takes longer. The timer now waits while a request is pending.

## R6. Rounds and numbers

**Decision.** `plan::round(entries, ix)` works out the number and the plan before it from the
transcript: count the asked plans back to the last approved one. Nothing is stored.

**Why.** After a restart the driver's copy starts empty and cannot count. Clear and rewind (`064`)
need no care. The number is restored with the entries, which is what FR-012 asks.

**A plan that was only shown is not in a round** and has no number: no approval would ever end it, so
an agent that never asks would reach "Plan 14". See the spec adjustments in `plan.md`.

## R7. Parts of a plan

**Decision.** `plan::parts(text)` splits a plan into headings, paragraphs, list items, code blocks and
other blocks (tables, quotes), each with its byte range, nesting depth and list marker. A list item's
part leaves out the lists nested in it, which are parts of their own. It uses the `markdown` crate 1.0
with its GFM options.

**Why.** Comments, the comparison and the 12-line cut all need the same parts, in the core. This is
the parser, version and option set the text component uses, so a part is what the user sees. It is
already built through GPUI, so nothing new is compiled. Splitting by hand goes wrong on nested lists
and fences.

**Alternatives.** The component's syntax tree: not reachable from a core crate. `pulldown-cmark`: a
second Markdown parser in the build.

**Panics.** The component guards the parser with `catch_unwind`. The core does the same and falls back
to one part holding the whole text.

## R8. Comparing two plans

**Decision.** `plan::compare(old, new)`: one line per part (kind and text, white space collapsed, no
list marker) goes through `coris_git::diff_texts`. In each run of removed and added parts, the k-th
removed is paired with the k-th added; a pair of the same kind that shares at least a third of the
words of the longer one is *changed*, the rest are *removed* and *added*. (With a half, step 2 of the
design's example, 4 words of 10, would read as removed and added.)

**Why.** The diff is already a dependency and well tested. Without markers, "3." becoming "2." after a
removed step is not a change. Pairing by position is simple and can be explained.

**Alternatives.** The best pairing over all parts: slower and harder to predict. Marking words inside
a part: not asked for.

## R9. Comments

**Decision.** `PlanComments` in `coris_agent::plan`, one per session, saved in the session's head
beside `Comments`. Each names its plan by `PlanReview::at` and holds the part's index, the quote and
the text. The message is, per draft in the order of the plan, the quote as a Markdown block quote, a
blank line and the comment ([contract](./contracts/comment-message.md)).

**Why not in the entry.** The window's entries are a mirror of the driver's, which replaces an entry
whole when its request changes. Comments kept there would be lost at the moment of the answer.

**Why not `Comments`.** Its key is a file, a side and lines, and it hides a sent comment when its
lines change. Plans never change after the answer.

**Drafts.** Those on the newest plan can be sent, unless it was approved. They become sent when
Coris takes the message into the queue, as in `030`, so they cannot go twice while it waits. From
then on the text is kept by the queue's row or by the message with Retry; removing that row is the
user's own act. Drafts on any other plan stay on it and can only be deleted (spec, Edge Cases).
Clear and fork copy the comments with the entries. A rewind (`064`) changes no comment: one is drawn
and counted only while its plan is in the chat, and is there again when the plan is.

## R10. Drawing

**Decision.**

- **Cut card**: one text view of the leading parts, enough for 12 lines, clipped at 12 line heights
  with the fade of the design. "Show all · n lines" counts wrapped lines with the estimate `collapse`
  uses for long messages.
- **Whole card**: one text view of the whole plan, as an agent message.
- **Show changes**: runs of unchanged parts are one view each; changed, added and removed parts are
  drawn alone with their mark.
- **Tab**: a virtual list with one row per part and its comments, because the comment field opens
  under a part.

The component's `max_lines` is not used for the cut: it lays out the whole document first (SC-006).
Parts and comparison are worked out once per plan and kept with the session's view.

**Pictures and HTML.** The plan's views use `raw_html(false)` and an `image_source` that always fails,
which shows the picture's alt text. One `MarkdownExtensions` value is reused: each new one makes the
component parse again.

**Selection.** Each row of the tab owns a `TextViewState`. The comment quotes its `selected_text()`,
or the whole part when that is empty. A selection across parts quotes the part whose button was
pressed.

## R11. The tab

**Decision.** `CenterTab::Plan(PlanTabId)` with `Shell.plan_tabs`, as diffs have: it can be moved and
split. A tab knows its session and plan, and whether it was opened while the plan could still be
answered. Only such a tab changes to the next plan of the round (US4.8). Tabs are not reopened after
a restart, like diffs.

## R12. Outside the chat

**Decision.** The dialog for a session not on screen gets a second form: "<agent> has a plan", the
session, the folder, the plan's title, Later and "Read plan". The notification has the title "<agent>
has a plan", the session's title and no "Allow once". `notice_action` also refuses `AllowOnce` for a
`Plan` request, whatever the notification offered.

A `switch_mode` request without a plan has no plan to announce. The dialog then keeps the request's
title with Later and "Open session", and the notification its text of today without "Allow once".

## R13. Saved sessions

**Decision.** No schema change and no new head version. The entry is a new enum variant, and the head
gains `plan_comments` with a default. Sessions saved earlier load as they are (US5.5).

**Limit.** A Coris older than this one cannot read a session that holds a plan entry. It reports the
session as unreadable and leaves its rows alone, as for any newer entry.
