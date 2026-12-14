# UI contract: Side chat

Element ids are for window tests; texts and sizes are the design's (`SideChat.dc.html` @ `dae88b2`).

## Entry points (shown only when offered, data-model.md)

| Where | Id / action | Opens with |
|---|---|---|
| Session header button | `side-chat-button`, lit while open | empty draft |
| Selection menu on an agent reply, first item | `selection-side-chat`, "Ask in a Side Chat" | the selection as a quote |
| Command | `menu::OpenSideChat`, "Session: Open Side Chat" | empty draft |
| Key | Ctrl Shift ; (Linux), ⌘⇧; (macOS), no context | empty draft |

Opening when a side chat is open adds the quote (if any) and focuses its composer.

## Panel (`side-chat`)

- Right of the chat inside the Chat tab; width 340, drag `side-chat-resize` between 280 and 480.
- Header: 2 px top line `theme` purple, side chat icon, "Side chat", `side-chat-keep`
  ("Keep as a session"), `side-chat-close` (×).
- First line `side-chat-intro`: Knows everything in “<title>” up to <HH:MM | now>. Nothing here goes back to it.
- Transcript: the chat's entries; an answer's toolbar has Copy and `side-chat-insert-<ix>` (Insert);
  footer "<time> · <cost> · <duration>", cost only when reported, no agent or model.
- Composer: placeholder "Ask about this session", chip "Read only" with the agent's name; Enter sends.
- Esc in the panel or × → close: with answers, dialog "Close the side chat? Its answers are deleted."
  (`dialog-cancel`, `dialog-confirm` "Close"); without answers at once.

## Refusals

A denied request's card reads "Refused: the side chat is read only".
