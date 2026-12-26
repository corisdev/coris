# Contract: interface

`PullRequest.dc.html` decides layout, sizes and words. Here is what it leaves open.

## Chip (cards 1, 6)

Id `pr-chip`; in the header after the branch, in a row of the sidebar at the right of the second line. New codicons: `git-pull-request`, `-draft`, `-closed`. It can be reached with Tab;
its name for a screen reader says all: "Pull request 128, a check failed, merge when ready is on". Grey when the last read failed, with "Last read 14 minutes ago" in the tooltip.
In the sidebar it goes first when room is short; a press opens the session and the popover.

## Popover (cards 2, 5, 7 to 12, 14)

At most as wide as the chat, scrolls when it is higher than the window. Tab goes top to bottom, Esc closes and gives the keys back to the chip. It is drawn from what was read last and
changes in place; the focus stays on the same row.

"6 passed" opens to the names. "Check now" reads at once and reads "Checking…" meanwhile. The comments (card 4) replace the popover's body, with a back arrow; the ticks go when it closes. A press beside the popover closes it.

"Add to message" reads "Reading the log…" while it waits, then closes the popover and puts the focus in the message box. A press on the place of a comment opens the file and closes the popover.

## The log's chip in the message box (card 3)

As an attachment. A press opens the exact text over the message box, read-only; a second press closes it.

## Dialogs (cards 8, 9, 12)

Frame and keys of the other dialogs. Cancel has the focus; Enter presses what has the focus; nothing is decided in the first 500 ms. While Coris reads again, the button reads "Checking…" and Cancel still works. When
it asks again, a line at the top says "This has changed since you opened it.", and Cancel has the focus again. One dialog for a pull request, in one window.

"Merge Now" with a merge queue reads "Add to Merge Queue".

## Lines and bars

Over the message box, one at a time, in this order: "GitHub turned it off …" with "Turn on…"; "#125 was merged into main" with "Archive…" and, when commits are left, "2 commits are only here" with "Show"
(the commit graph on the branch); "#128 was closed without merging"; the hint. Each but the hint goes with ×, or when the session is archived.

A message of "Fix failing checks" has "Sent by Fix failing checks · 1 of 3" where the time stands.

The archive dialog: "was merged into main in #125"; "Merge when ready stays on: GitHub merges #128 without this session."

## Hint (card 6)

"How" opens <https://cli.github.com>. "Open terminal" opens a terminal with `gh auth login --hostname <host>` typed and not run; Coris looks again when its window comes to the front.

## Settings

Git › Pull request status, a section of its own since it is for the user only and "Pull request creation" is kept for each repository: "Show status from GitHub", "Reads checks and reviews with gh, GitHub's own tool." General › Notifications: "Pull request needs you".
