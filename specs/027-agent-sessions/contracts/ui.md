# Contract: interface

Layout, sizes and wording come from the specs named in [spec.md](../spec.md) (`003`, `006`, `011`, `012`, `013`) and from the screens at `26e4c8c`. Where they are silent, the chat follows the spec's Look and feel section, as detailed in research R15. New sizes go into `theme.rs`.

## Sessions sidebar (`sessions.rs`)

- **Groups**: one per workspace folder, in workspace order, with that folder's sessions newest first. Sessions whose folder has left the workspace go under "Other".
- **Row**:
  - title (ellipsis), agent name, and the branch, after a worktree icon labelled "Own worktree", or "in your working copy";
  - `+added −removed` from the review tally, always in view: a long branch is cut with an ellipsis;
  - the state at the end: a spinner and the elapsed time for Running, the Approve chip for Needs approval, "Starting…", "Idle", "Done", or "Failed" in `danger`.
  - A small hollow dot marks a session whose agent process is stopped; it reconnects on demand.
- **Click** selects the session.
- **Menu** (right-click or "⋯"): Rename, Open in terminal, Show ACP log, End session (live sessions), Reconnect (disconnected), Retry (Failed), Remove worktree (ended worktree sessions), Close session (no turn running; out of the sidebar, kept in the history), Delete session (ended). A × on hover closes the session too.
- **"+ New session"** opens the dialog.

## Title bar and status bar

- Counters show the running sessions and the pending requests across the workspace. Clicking the approval counter selects the oldest session with a pending request.

## New session dialog (`new_session.rs`, new)

Built to `006-new-session` and `NewSession.dc.html`:

- **AGENT**:
  - Each card shows "Found on this computer", or "Will be fetched on first start" for the `npx` fallback.
  - A missing agent is dimmed and reads "Not installed: `<program>` not found".
  - A missing built-in agent also has **Install**: it runs the pinned `npm install` on the background executor, shows an inline progress line, and then shows npm's error or makes the card selectable.
  - When no agent is found, Start session is disabled.
- **FOLDER**: chips. The preselected folder is the selected session's, else the first.
- **RUN AS**: Chat (disabled without `acp`) and Terminal (disabled without `cli`).
- **WHERE IT WORKS**:
  - New git worktree, with the branch field (suggested name, R11) and the base chip (default branch preselected). Disabled for a folder that is not a git repository.
  - In the folder itself, with the warning "Another session already works in this folder's working copy." when one does.
- **TASK**: multi-line. ⌘/Ctrl+⏎ starts.
- **Start session**: validation messages appear under the branch field. Worktree creation runs in the background. The dialog closes once the session exists.

## Agents and usage (`agent_usage.rs`)

- At the foot of the sessions sidebar (`Main.dc.html` @ `ec65498`): "AGENTS · USAGE", then a 26-high row per registry agent: a 7 dot, the name, and "Not installed" or a 44×4 meter and the percentage (30 wide, `TEXT_SM`) of the tightest limit the agent reports. Blue (`primary`) below 70%, `warning` from 70%, `danger` from 90%; the percentage is `muted` below 70%.
- A click opens the usage popover above the section (380 wide): agent tabs, Refresh and Close; PLAN LIMITS (name, "<p>% used", bar, "Resets in …"); IN CORIS · LAST 24 HOURS (Sessions, Tokens "in … · out …", Cost "reported by the agent"); a footer with when the limits were reported. Escape, Close or a click beside it closes it.
- Quota comes from `AgentEvent::Quota` (ACP `quota/status` at start and on Refresh, and `quota/status_update`); nothing starts an agent.

## Chat (`chat.rs`)

A virtualised `gpui::list`, max 760 wide, centred. The entries follow R15:

| Entry | Rendering |
|---|---|
| User | Soft bubble on `selected`, right-aligned, max 520 |
| Agent | Unframed Markdown `TextView`. Code blocks on `sunken` with a copy button on hover. A caret at the end while streaming |
| Thought | One muted line, "Thought for <n>s ›", collapsed; click expands the text in `muted` |
| Plan | A checklist with ○ / ◐ / ✓, updated in place; done items are struck through in `muted` |
| Tool call | One row 32 high: glyph (spinner, ✓ `success`, ✕ `danger`, – cancelled), verb, target (code font, `muted`), and on the right `+n −m`, the exit status or the match count. Consecutive calls share one quiet frame. Click expands the output (200 lines, "Show all"); "Open" opens a file target |
| Edit tool call | The row plus an inline unified diff of up to 12 lines, with "Show full diff" |
| Permission | An inline card at the end of the transcript: the title, the command in a code block or the diff, and buttons from the option kinds with number hints ("1 Allow once", "2 Always allow cargo test", "3 Deny"). ⏎ picks the first allow option and Esc the first reject option. After a decision, a single muted line takes its place ("Allowed once", "Denied", "Cancelled") |
| Turn summary | "<n> files changed +a −r · Review · Keep all · Reject all"; after a decision, "Kept" / "Rejected 2 of 5 hunks" |
| Notices | "Stopped by you"; "Still starting… · Cancel"; "Disconnected: <hint> · Reconnect"; failure box with the hint, "Show output", Retry and Open in terminal; "Login needed" with the agent's methods (a terminal method opens a terminal tab); "Cannot continue this conversation · Start new conversation"; "New conversation" divider |

- **Status line** (`Main.dc.html` @ `ab12363`): the transcript's last row, right under the last entry, while a turn runs; its clock is redrawn every second, 24 high, `TEXT_BASE` in `muted`: the spinner (11, `agent`), one verb per turn in `foreground`, picked from a Claude Code style list and kept while tool calls run (their group line says what runs), then right after it the elapsed time with its seconds ("45s", "4m 5s", "1h 5m 3s"); no stop hint (Stop and Esc in the composer stop the turn). Hidden while the last entry is the agent's text and in Needs approval. Reduce motion: a still spinner.
- **Turn time**: when a turn ends, however it ended, the time it ended ("3:42 PM") under it at the right, `TEXT_SM` in `subtle`; hovering shows the date, time and time zone ("Sunday, December 13, 2026 3:42:07 PM +07 (Asia/Ho_Chi_Minh, UTC+07:00)").
- The view follows the bottom while the user is at the bottom. Scrolling up stops it, and a "↓ New messages" pill returns to the end.
- Expanding and collapsing fades over 120 ms, and nothing jumps while text streams.
- Number keys, ⏎ and Esc act on the oldest pending request when the composer is empty (US3.8).

## Review (`diff_view.rs`)

- **Review** opens a diff tab for the turn: the files on the left, the unified diff on the right, with **Keep** and **Reject** on each hunk header and each file, and Keep all and Reject all in the tab's bar.
- When a reject no longer applies, a toast says "<file> changed since; this hunk no longer applies."
- An open editor tab of a changed file marks the agent's pending hunks in the gutter, with Keep and Reject in place (⌘Y / ⌘N).

## Composer (`composer.rs`)

- One rounded field, with the controls on its bottom row inside it. The placeholder is "Ask <agent name>".
- ⏎ sends and ⇧⏎ adds a newline.
- The field starts at 2 rows and grows with its text up to the whole rows that fit in 35% of the chat's height, then scrolls inside; the cap is measured as the chat paints, so it follows the window as it is resized, and the field shrinks back as text is removed or sent.
- Disabled with a reason in Starting ("Starting…"), Done (resumable: "Send a message to continue") and Failed.
- Send becomes Stop while a turn runs, and Esc in an empty composer stops it.
- **Agent**: the session's agent, fixed. **Model**: the agent's model option (category `model`), hidden when absent; the button shows the model and the effort. **Mode**: the agent's modes, with a mode that skips permissions confirmed once.
- The model and mode buttons open popups above them (`Main.dc.html` @ `c31c1b2`), one at a time, closed by Esc or a click beside them:
  - **Model menu** (390 wide): "MODEL", the models with their description and a tick; an Effort row of steps when the agent has a `thought_level` option; footer "The list comes from <agent>. This session only."
  - **Mode menu** (440 wide): "MODE" with Shift / Tab keycaps and "to switch", each mode with its icon (hand for ask, code for accept edits, clipboard for plan, else its letter in a ring), description and tick; footer "This session only".
- ⇧⇥ in the composer switches to the next mode. A choice in a session that is not open reopens it first (no prompt).
- **Commands** (US1.15): the square-slash button left of the agent, shown once the agent offered commands. "/" at the start of the field, or the button, opens the **Commands menu** above the whole field, so the field stays in view (440 wide, scrolls past 340): "COMMANDS", rows "/<name>" with the agent's hint in `subtle` and the description in `muted`, the highlighted row in `selected`; "No command matches"; footer "Commands and skills from <agent>. This session only." ↑ ↓ move, ⏎ / ⇥ / click put "/<name> " in the field (before typed text when opened by the button), Esc closes; ⏎ with nothing listed sends.
- The draft is kept per session.

## Permission from another session (`dialog.rs`)

- Uses the `013` "agent permission" dialog, opened when a request arrives for a session that no pane shows.
- One dialog at a time, oldest first. It has Open session, Deny and Allow once.

## Split view

- Each Chat pane is bound to its own session. Selecting a session in the sidebar binds it to the focused pane.

## Terminal sessions

- RUN AS Terminal opens a `020` terminal tab running the agent's CLI in the working directory. For Claude Code and Codex the task is passed as an argument.
- The session row follows the terminal's process.

## ACP log

- "Show ACP log" opens a read-only tab with the redacted traffic and stderr of the session's agent process (R16).

## Quit

- With live sessions, quitting asks for confirmation through `013`: "Quit Coris? <n> agent sessions are running and will be stopped."
- On confirmation, every process is shut down with the stop sequence and the sessions are saved.

## Editor integration

- `FileReadRequested`: answered with the dirty buffer's text, or `None`.
- `FileWriteRequested`: for an open buffer, the text is applied as one edit transaction, the buffer is saved, and the request is answered `written: true`; otherwise it is answered `false`.
- `FileChanged`: a clean tab of that file reloads.
