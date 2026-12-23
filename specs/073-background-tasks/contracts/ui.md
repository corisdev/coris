# Contract: what the user sees

Design: `screens/BackgroundTasks.dc.html` @ `b882446`, cards 1 to 6. It decides sizes and colors.

## Texts

| State | Card | List |
|---|---|---|
| Running | "In background · 4m 12s" | last line of output · "4m" |
| Running, monitor | the call's own row, running | "Monitor · waiting" |
| Stopping | "Stopping…" | "Stopping…" |
| Running after a failed stop | "Could not be stopped", Stop | same |
| Finished, Failed, Ended, Stopped | "<State> · 48s", then the reason | "<State> in 48s" |
| Stopped as Coris closed | "Stopped when Coris closed · 2h 10m" | same |
| Not known | "Not known", "<agent> has gone; it may still run" | same |

- Chip in the composer: "<n> running", beside the sub-agents' chip.
- Sidebar row: terminal icon and number, tooltip "<n> background tasks" ("1 background task").
- Line in the chat: "Went on by itself", then " · <reason>" when there is one.
- Tooltip in the list for a task that cannot be stopped: "The agent ends this itself".

## The list

RUNNING newest first, ENDED at most 10. Closed by Esc, × and a click outside. The name scrolls to the
card when there is one; for a sub-agent's task it opens the sub-agent's transcript.

## The output tab

`CenterTab::TaskOutput(OutputId)`: one per task, not restored after a restart. The id is a number of
the window's list of output tabs, which holds the session and the task; `CenterTab` stays `Copy`.

| Part | Behavior |
|---|---|
| Header | "<state> · <time> · started by <agent>", Find, Copy all, Stop |
| Body | follows at the end; scrolled up it stays and shows "Jump to the end" |
| Keys | Find and Copy as in a terminal; everything typed is ignored. The menu has Copy and the link rows |
| Links | the modifier and click of `071`; relative paths start at the session's folder |
| Top | "Earlier output is not kept" when something was cut |
| No output shared | "<agent> does not share this task's output", the command, the time |

Copy all copies plain text.

## Questions

One question per action, destructive (`013`). "1 background task will stop: pnpm dev." or "5
background tasks will stop: a, b, c and 2 more." Quit: "2 sessions are working and 3 background
tasks run. All of them will stop." With one task alone: "1 background task runs and will stop."
Only sessions with a turn count there. A name is cut at 60 characters. Notifications and the protocol log never hold a task's name or
output.
