# Research: Side chat

Decisions for `specs/029-side-chat/spec.md`. Code facts are from the tree at `0a2508b`.

## R1. Fork at the latest position, without a cursor

**Decision**: the side chat forks with `session/fork` and no `cursorId`. ACP says that without one
"the Agent chooses the position to fork at … and SHOULD fork at the latest position it can", which
is the spec's "the copy ends at the last finished step". `coris_agent::acp::Conn::fork_session`
takes `cursor: Option<String>`; Edit (`028`) keeps passing its cursor. The time in the panel's first
line is the moment the fork is made (the agent picks the step; Coris cannot see which); before the
first question it reads "up to now".

**Alternatives**: the newest fork cursor the agent announced. Cursors sit before user messages
(`028` Edit), so the copy would lose the whole running turn. Replaying the transcript into a new
session is forbidden (`027` FR-018, spec FR-001).

## R2. Where a side chat lives in the UI

**Decision**: `AgentSessions` keeps side chats apart from its session list:
`side: HashMap<SessionId, SideChat>`, keyed by the main session. A `SideChat` holds an ordinary
`SessionView` (transcript, composer, list state, quotes) plus its own fields (data-model.md).
`session()` / `session_mut()` look in both places, so the driver's events reach the side chat
unchanged, while everything that walks `sessions` (sidebar, counts, waiting, the debounced save,
restore, idle stop) never sees it. Keep moves the view into `sessions`.

**Alternatives**: a flag on `SessionView` in the same list: every walk of `sessions` would need a
filter, and one missed filter leaks a fork into the sidebar or the database.

## R3. Read only, enforced in the driver

**Decision**: the driver's per-session record gains `read_only: bool`, set when it opens a side
fork and cleared by Keep. In `permission()`, before the policy: a request of kind Edit, Command or
Other is answered with the agent's reject option and recorded as Denied with the reason
"Refused: the side chat is read only". Read and Fetch go through the policy as in any session
(Fetch is not an edit or a command). `fs/write_text_file` from a read-only session is answered with
an error and changes nothing. Other is refused because Coris cannot tell what it does.

**Alternatives**: the UI answering the cards: a card would show as Pending first, and a UI bug
would let a write through. The driver already owns the policy (`015`).

## R4. The fork's mode, and when the side chat is offered

**Decision**: a pure function in `coris_agent`, `SessionModes::side_mode(&self) -> SideMode`:

- a mode that reads only, not skipping permissions, whose id or name contains "plan" or "read"
  (Claude Code `plan`, Codex `read-only`) → `Set(id)`;
- else the main's current mode when it does not skip permissions → `Keep`;
- else the first mode that does not skip permissions → `Set(id)`;
- no modes at all → `Keep` (the agent asks; Coris refuses what R3 lists);
- every mode skips permissions → `Unavailable`.

The side chat is offered when the agent advertises fork and `side_mode` is not `Unavailable`
(Clarifications 2026-12-14). With `Set(id)` the driver sends `session/set_mode` on the fork and
waits for its answer before it reports the fork open, so the first question never reaches a fork
still in the main's mode; a failed set_mode fails the fork, which is then closed (spec edge case
"the fork fails").

## R5. Close and delete with the agent

**Decision**: `AgentCaps` gains `delete` (`sessionCapabilities.delete`, stable in ACP). A new
driver command closes a side fork: cancel its turn if one runs, `session/close` when the agent has
close, `session/delete` when it has delete, then drop the session. The Claude Code adapter has both.
Today's `close` (`027`) only forgets the session locally; it is left as it is.

## R6. History

**Decision**: `listed()` leaves out the agent session ids of open side chats and of side forks
closed during this run (`hidden_forks`, in memory). An agent without delete may still list a closed
fork after a restart; that is accepted (spec: "deleted when the agent supports delete").

## R7. Keep as a session

**Decision**: the `SessionView` moves from `side` into `sessions` with the title
"Side: <first line of the first question>" and `title_set_by_user`, is marked dirty (saved like any
session), the driver clears `read_only`, and the mode becomes the main session's current mode
(spec US3.4). The selection stays on the main session; the new session appears in the sidebar under
the same folder. No "kept from" field is stored: nothing shows it.

## R8. The panel reuses the chat renderer

**Decision**: `chat::chat` takes a `ChatKind` (`Main`, `Pane`, `Side`) in place of `in_pane: bool`.
`Side` draws the panel's header (purple top line, side chat icon, "Side chat", Keep as a session, ×),
its first line, the transcript with Copy and Insert on answers, and the composer with the placeholder
"Ask about this session" and the "Read only · <agent>" chip; it leaves out the session chips, the
done button and the usage button. When the main session has an open side chat, `chat` for `Main` and
`Pane` lays the chat and the panel side by side. Element ids inside the panel sit under its own
`side-chat` id.

**Alternatives**: a second renderer for the panel: it would copy most of the 500 lines of `chat`.

## R9. Entry points

**Decision**: `menu::OpenSideChat` (035's handler-less action) gets a handler while the selected
session offers a side chat; the palette lists it as "Session: Open Side Chat" through 035.
Bound to Ctrl Shift ; (Linux) and ⌘⇧; (macOS) with no context. The header button (`side-chat-button`)
sits in the session header and is lit while the panel is open. "Ask in a Side Chat" is the first
item of the selection menu on an agent reply. Esc in the panel closes it (US3.1); Esc elsewhere is
unchanged.

## R10. Lifecycle

**Decision**: ending, closing or deleting the main session, and quitting, close its side chat
without asking (R5). Side chats are never saved. On quit the close and delete requests are sent
before the processes stop; they are best effort.

## R11. A main session not open with its agent

**Decision**: the first question reconnects the main session as `027` US5.8 does and forks when it
is connected (the pending question waits in the `SideChat`). A session that cannot be loaded or
resumed fails the question with the reason; the panel stays open.

## R12. Tests

**Decision**: `coris_agent` driver tests with the fake agent: fork without cursor (`session/fork:<id>:`
recorded), set_mode before the first prompt, Edit/Command/Other refused with the reason, write
refused, close and delete recorded, Keep lifting read only. Unit tests for `side_mode`. The fake
agent gains `delete` (capability and `session/delete` recorded). `coris_ui` window tests for SC-005.
