# Contract: the card and the diff (087)

Layout: `screens/CodeReview.dc.html` @ `94ba595`.

## Card

| Part | Text |
|---|---|
| Title | "Code review", then what the user typed after the command, if anything |
| Counts | `findings::summary`; "Select important" when one of those can be ticked |
| Row | tick (on hover, focus or when any is ticked), level icon, title; below: level · place · state |
| Open row | `text`, "WHEN IT GOES WRONG", `scenario`; Fix This, Show in Diff, Dismiss |
| None | "No findings." "The agent found nothing to report. That does not prove the code is right." |
| Left out | "2 findings could not be shown" |
| Changed code | "The code has changed since this review", Review again |
| Without a list | "Stopped by you after 1m 52s" or "Did not finish" with the reason; "No findings were handed over."; Run again. The plain "Stopped" line is then not drawn as well |
| Walk Through | In the title's row, once a finding can stand in a diff; disabled with the tooltip "None of these lines is in the changes". "2 are not in the diff" beside the counts while a walk runs |
| Foot | "None selected" / "2 selected", Dismiss 2, Fix 2 Selected |
| Older card | One line with title, time and counts; a click opens it |

| State | Text | Button |
|---|---|---|
| Queued | Queued | Show (the row in the queue) |
| Fixing | Fixing | |
| Changed | Changed +4 −1 | Review |
| File changed | The file changed in this turn. Coris did not see who changed it | Show in Diff, Try again |
| No edit | No edit to this file | Review, Try again |
| Could not fix | Could not fix · “<last line>” | Try again |
| Dismissed | struck through | Undo |

"Run again" and "Review again" put the saved command in the message box. They are there only when the command is known, and disabled with
the tooltip "The message box is not empty" when it holds a draft.

Under 360 px the buttons stand below each other. A long path loses its start; the tooltip has all of it.

## Keys (context `CodeReview`, with focus on the card)

| Key | Does |
|---|---|
| ↑ ↓ | Previous, next finding |
| Enter | Opens or closes it |
| Space | Ticks it |
| ⌘/Ctrl Enter | Fixes the ticked ones, or this one |
| Delete, Backspace | Dismisses it |
| ⌘/Ctrl Z | Undoes the last Dismiss |
| Esc | Clears the ticks; with none, goes on as before (stops the turn) |

A row's accessible name: "<title>, <level>, <place>, <state>".

## Diffs

In Review diff, and in the Changes diffs that already take comments (`diff_owner`): under the line where the finding is now, on the new side.
A finding without a line stands above the first change of its file. Shown are findings of all cards still in the transcript that are not
dismissed and whose place is Same, Moved or NoLine.

| Part | Text |
|---|---|
| Header | review icon, "Code review", level, agent's name, state if not Open |
| Buttons | Fix This, Comment, Dismiss |
| During a walk | "1 of 3", Previous, Next in the header of the finding it is at; disabled at the ends |
| Folded | review icon beside the line, tooltip with the title; important ones start open |

A change in Review diff made by a fix has the line "For: <title>" under its header; with several findings of that file in the
turn, "For 2 findings", all in the tooltip.

"Walk Through" goes through the findings of one card that stand in the Changes diffs, in the card's order. It opens the file's diff, scrolls to the
finding, opens it and focuses its header. The walk ends when its finding's diff is closed or another card's walk starts.
It is not saved.

"Show in Diff" opens the Changes diff at the line if it is in one, else the file at the line.
