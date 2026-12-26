# Data model: Between sessions

## Saved with the transcript

`Entry::Session(SessionStep)`:

| Field | Type | Rule |
|---|---|---|
| `SessionStep.id` | `RequestId` | The call, while it waits |
| `SessionStep.at` | `u64` | Unix milliseconds, later than every step before it in the window (`Between::stamp`): with the session, its name for good |
| `SessionStep.tool_call` | `Option<String>` | The agent's own report of the call, which is not drawn |
| `SessionStep.call` | `SessionCall` | What was asked for |
| `SessionStep.with` | `Option<Peer>` | The session it is about: id, title and agent when it came |
| `SessionStep.state` | `StepState` | |

`SessionCall`: `List`, `Read { last }`, `Message { text }`, `Rename { name }`, `Archive`, `Suggest(Task)`: one
for each call.

| Field | Rule |
|---|---|
| `Message.text`, `Task.prompt` | 1 to 20,000 characters, else the call is refused with the limit |
| `Rename.name`, `Task.title` | 1 to 100 characters, one line |
| `Task.reason` | At most 500 characters |
| `Read.last` | 1 to 50, 12 when it is not given |
| `Task.folder` | As the agent named it. Not a folder of the workspace: the draft opens in the session's own and says so |

`StepState`:

| State | Means |
|---|---|
| `Waiting` | Waits for the user's permission. Saved as `NotDone(TurnEnded)` |
| `Held` | Waits as the tenth message was sent. Saved as `NotDone(TurnEnded)` |
| `Done { by, how }` | `by`: `Settings`, `Mode`, `Once`, `Session`, `Pair`, or none for a suggestion |
| `NotDone(Why)` | Nothing happened |

`how`: `Listed(n)`, `Read(n)`, `Started`, `Queued`, `BehindAnswer`, `Kept(KeptWhy)`, `Renamed { from, undone }`, `Archived { worktree }`,
`Suggested`. `KeptWhy`: `Closed`, `NoStart(reason)`.

`Why`: `Denied`, `DeniedBefore`, `Settings`, `NotHere`, `Itself`, `Archived`, `Terminal`, `NotTrusted`, `Stopped` (Stop Messages), `Removed` (from the
queue), `TurnEnded`, `TimeOut`, `Failed(reason)`.

`OutgoingMessage.from: Option<FromSession { peer, step }>`: set for a message of a session, `step` is `SessionStep.at` in the sender's chat.

`QueuedMessage.kept: Option<KeptWhy>`: why the row waits for the user to start it. The queue is saved with the session (FR-015).

`Task.state`: `Open`, `Draft(at)`, `Here(at)`, `Dismissed`. Changed by the user only.

## In memory: `Between`, one for a window's workspace

| Field | Rule |
|---|---|
| `pairs` | For two sessions, in either order: `allowed`, `count` |
| `held` | Calls that wait since `count` is 10, in their order |
| `readers` | Sessions the user allowed to list and read |
| `denied` | Sender, its turn, receiver, text |
| `notes` | What to tell a sender with its next answer (research R10) |
| `suggested` | Sender, its turn, how many |

Gone when Coris closes. When a session is archived or deleted, all of it that names the session goes.

## How a call is decided

In this order; the first that applies:

1. The call does not read, a text over its limit among them: the agent gets the reason, no step stands.
2. The sender's folder is not trusted: `NotTrusted`.
3. The action is `Deny`: `Settings`.
4. The session is not in the list the sender may see: `NotHere`; is the sender: `Itself` (not for `Rename` and `Read`).
5. `Message` only: receiver archived or in a terminal; the same text denied in this turn.
6. `Message`: `count` is 10: held. The pair is allowed: goes. Else asks.
7. `Archive`: asks.
8. `List`, `Read`: the session was allowed, or the level with the mode is Allow: goes. Else asks.
9. `Rename`: the level with the mode is Allow: goes. Else asks.
10. `Suggest`: always goes, at most 10 a turn.

Everything from 2 on is looked at again when the user answers, as the world may have changed.

**Who is in the list**: chat and terminal sessions of the window's workspace that are not closed copies, except side chats, hidden sessions, and
other attempts of the sender's own group. Closed and archived ones are in it, said as such.

## The count

`count` goes up by one with each message that was started, queued or kept. It goes to 0 when a message of the user goes out in one of the two, and
with Continue. Stop Messages removes the pair and settles what is held.

## Archive

`Loss { working, commands, uncommitted, worktree }`: measured when the card opens, and again when the user presses. When the second has a turn, a
command or an uncommitted file more or less than the first, the card shows the new numbers and asks again (FR-009). A worktree that another session
still works in is not offered.

## Settings

`permissions.session_read | session_message | session_rename | session_archive`: `allow`, `ask`, `deny`; Ask by default. `allow` for `session_message` and
`session_archive` reads as `ask` and is a problem of the file, as an unknown value is.
