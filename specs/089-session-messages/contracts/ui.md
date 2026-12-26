# Contract: interface

`SessionMessages.dc.html` decides layout, sizes and words. Here is what it leaves open.

## Send to Session… (cards 1 to 3)

On a message's toolbar, in the menu over a selection, in "⋯", in the Session menu and the palette. The picker is a palette: field, list, "New session".
Enter puts the text in, Ctrl Enter (macOS: Cmd Enter) also opens that session, Esc closes. A row that cannot take text is dimmed, skipped by the arrows,
and says why. The toast "Put into the message box of “X”" has Open. "Draft" stands in the row of the other session until its message box is empty or sent.

"New session": the New session draft with the quote in it.

## Cards that ask (cards 5, 6, 8)

One look, as the permission card. The focus is on the first button; in the archive card on Deny. In the first 500 ms Enter does nothing. The whole text
scrolls inside the card after 12 lines; it is never folded.

A card that comes up does not take the keys from the message box. It gets them when its session is opened from its chip, from the count or from a
notification (`focus_question`).

| Card | Title | Buttons |
|---|---|---|
| List | "Claude Code wants to see the sessions of this workspace" | Allow once, Allow for this session, Deny |
| Read | "Claude Code wants to read “X”" | the same |
| Message | "Claude Code wants to send a message to another session" | Allow once, Allow for these two sessions, Deny |
| Rename | "Claude Code wants to rename a session" | Allow once, Always allow renaming, Deny |
| Archive | "Claude Code wants to archive “X”" | Archive Session, or Archive and Remove Worktree; Deny |
| Paused | "Messages are paused" | Continue, Stop Messages |

Under List and Read: "What it reads goes to its provider." The paused card stands in the sender's chat as its step, and over the message box of the other session.

A dialog, toast or notification for one of these says that the session waits, without the text, and only opens it.

## Steps, received messages, queue (cards 4, 7, 10)

A step is one line with its result; on a message a click opens the text. What was listed or read is not kept, so nothing opens there. Names are links
to the session. The step replaces the agent's own report of the call.

A received message is a card on the left with an envelope, folded after six lines ("Show 14 more lines"). No Edit, no Fork before it.

A queue row of a session has the envelope and the sender's name, and no Edit; "Steer" is not offered. A kept one says "It came while this session was
closed." or the reason, with Start Turn and Remove.

## Over the message box

"Exchanges messages with “X” · 3 of 10" with Stop Messages, one line for each other session, while the two are allowed.

"This agent cannot send messages to sessions. Use “Send to Session…” yourself." stands in the session's "⋯" menu under Send to Session….

## Suggested tasks (card 9)

As the card. Suggestions of one turn that follow each other are one card. Dismiss has Undo in its place until the next message.

## Settings › Permissions

Four rows under a heading "OTHER SESSIONS". The two that cannot be allowed have no Allow.
