# Research: Agent sessions over ACP

Versions checked on 2026-12-12 against the crates.io index and the sources in `~/.cargo/registry`:
`agent-client-protocol` 5.9.0 (pins `agent-client-protocol-schema` =1.25.0), `futures` 0.3.32.
Local tools: Node with `npx` (through fnm), `claude` installed, `codex` not installed.

**Reference clients read on 2026-12-12**:
- Zed @ `7d0c075`, crates `acp_thread`, `agent_servers`, `agent_ui`: SDK 5.8, v1 by default.
- Athas @ `937fe4a`, crate `agent_ui`: GPUI, its own JSON-RPC over `agent-client-protocol-schema` 1.9.

The user's direction is to take whichever does it better, prefer what is faster and lighter, spend no agent tokens Coris does not need, and give the chat the polish of Claude Code for VS Code (spec, Clarifications). Each decision below names its source.

## R1. ACP library, protocol version and transport

- **Decision**: `agent-client-protocol = "5.9"` with **no features**, in `coris_agent` only. It speaks stable protocol **v1** (`Client.v1()`, `v1::schema`) and enables no `unstable_*` feature.
  - Coris spawns the adapter itself with `std::process::Command` and bridges its pipes to the SDK's `Lines` transport (`Lines::new(sink, stream)`, the transport Zed uses). This uses three plain threads: a stdin writer fed by a `futures::mpsc` receiver, a stdout line reader, and a stderr line reader.
  - Invalid UTF-8 is decoded lossily, and a line that is not JSON reaches the SDK as a malformed frame (R9). This is Athas's approach to the pipes.
  - Coris sets the working directory to the first session's directory, adds the environment of R13, and on Unix calls `process_group(0)`.
- **Rationale**:
  - Lighter: there is no `async-process`/`async-io` reactor, and the SDK keeps only `futures` and `serde`.
  - Coris controls the working directory, the process group and the stop sequence (R9). The SDK's `AcpAgent` has no working directory setting.
  - The protocol handling stays with the official SDK, as in Zed, rather than our own JSON-RPC as in Athas. Request ids, cancellation (`$/cancel_request`) and every schema type come with it.
- **Alternatives**:
  - The SDK's `process` feature (`AcpAgent`): no working directory, and an extra reactor.
  - Athas's own JSON-RPC client: about 700 lines to maintain, plus schema drift.
  - Protocol v2 (`unstable_protocol_v2`): Zed only tries it behind a beta flag.

## R2. One process per agent, one thread per process (Zed)

- **Decision**: one adapter process per agent, shared by every chat session of that agent in the workspace, as in Zed's `AgentConnection`.
  - Sessions with different directories (worktrees) share it: ACP gives each session its own `cwd` in `session/new`.
  - Each process has one driver thread (`coris-acp-<agent>`) that runs the SDK connection with `futures::executor::block_on`.
  - **Commands in** (`AgentCommand`, one channel per process): new, load or resume session; prompt; cancel; decide; answer a read; set mode or config; close session; shut down.
  - **Events out** (`AgentEvent`, tagged with the Coris `SessionId`): state, conversation changes, permission requested, file read requested, file written, stderr, agent ended.
  - Agent→client requests are routed by the ACP session id to the Coris session (Zed v1.rs:10756). A notification for an unknown session is buffered until `session/new` returns, as Athas does (client.rs:144-165), because some agents send updates first.
  - Handlers never wait on the user. They store the `Responder` in a map and return; a later command answers it. This is the shape of both Zed and Athas.
  - The UI drains events in a GPUI task, coalesced per frame (R8).
- **Rationale**:
  - **Lighter**: one Node adapter costs about 100–200 MB, and four sessions on one process save hundreds of MB (SC-010).
  - **Faster**: a second session needs no process start or `initialize` (spec US1.13).
  - The thread keeps GPUI out of `coris_agent` (Principle I).
- **Isolation**: a crash affects only that agent's sessions. They reconnect on their next message through `session/load` (R9), as Zed's recovery does (conversation_view.rs:1207). Sessions of other agents are untouched (SC-007).
- **Alternatives**:
  - One process per session (the earlier plan): heavier, and the extra isolation is not needed given reconnect.
  - Athas's one process per `(agent, cwd)`: since every worktree has its own cwd, this is in practice one process per session.

## R3. Testing without a real agent

- **Decision**: a scripted fake agent built from the same SDK (`agent_client_protocol::Agent.v1()`), in `coris_agent::testing` behind a `test-support` feature.
  - **In process**: `Channel::duplex()` gives a connected pair, so the driver runs against the fake without a process. Unit tests and `coris_ui` window tests use this.
  - **As a process**: `src/bin/coris-fake-agent.rs` (`required-features = ["test-support"]`) speaks over stdio through `Lines` and reads a script named on its command line. `tests/process.rs` covers spawn errors, stderr, a crash mid-turn with reconnect, two agents where one is killed (SC-007), the stop sequence, and the idle stop.
  - A **script** is a list of steps keyed by the prompt text: text chunks with message ids, a thought, a plan with updates, a tool call with upserts and updates, a permission request with branches on the answer, a file read or write, an edit written behind Coris's back, wait for cancel, exit with a code, a stderr line, a non-JSON line, the "aborted" error, and replay on `session/load`.
- Under `cargo test --workspace`, the dev-dependency `coris_agent/test-support` of `coris_ui` turns the feature on, so the bin and its tests run in the normal gate.
- The real adapters are checked by hand in `quickstart.md` §5.

## R4. Client capabilities

- **Decision**: `initialize` offers `fs.readTextFile`, `fs.writeTextFile`, `auth.terminal` and the `_meta` key `terminal-auth`, so that agents use terminal login (Zed, Athas). The terminal capability is **not** offered (spec, Out of scope).
  - **Read**:
    - The path must be absolute and inside the session's directory after canonicalisation: symlinks resolved, and a missing file checked through its parent.
    - When the file is open in an editor, the UI returns the buffer's text, unsaved edits included (Zed acp_thread.rs:8395, Athas). Otherwise, or after 2 s without an answer, the core reads the disk (Athas's fallback).
    - `line`/`limit` are 1-based. A start past the end gives `invalid_params`, as in Zed.
    - A path outside the directory is refused (FR-012). Athas asks the user instead; that is a later refinement.
  - **Write**: the same path rule. The write is applied at once (Zed, Athas). The UI writes through the open buffer when there is one and then saves it (Zed 8473-8571), or the core writes the disk. Either way the text before the write is recorded for review (R5), and `FileWritten { path, before }` is emitted.

## R5. Permissions and edit review (FR-009, FR-010, FR-011)

- **Permissions**, as both clients do:
  - `session/request_permission` becomes a `PermissionRequest` entry on its tool call.
  - The buttons map to option **kinds** (`allow_once`, `allow_always`, `reject_once`, `reject_always`), never to positions. The agent's own label is used when it says more. Number keys 1–4 follow the button order, ⏎ picks the first allow option and Esc the first reject option (Athas render.rs:1907).
  - Answers:
    - `Selected(option)` when the user chooses;
    - `Cancelled` on Stop, session end or quit;
    - `Cancelled` also when the SDK's `$/cancel_request` arrives (Zed v1.rs:10567), or when a new request on the same tool call replaces the old one (Zed 7158).
  - Nothing is auto-approved: neither Zed nor Athas does so for external agents. Settings › Permissions waits for `015` Part B (FR-011).
- **Edit review after the write** (Zed's `ActionLog` and `agent_diff`; Athas's `review/store.rs`):
  - `ReviewStore` in `coris_agent` is pure: per session, per turn, per file, it holds the text before the turn's first change to the file and the agent's latest text. Hunks are computed with `coris_git::diff_texts` (R10), so `coris_agent` depends on `coris_git` for that pure function only; worktree commands are still called by the UI after the trust check.
  - Keep marks hunks accepted. Reject computes the reverse of those hunks against the file's **current** text and applies it only when it still applies cleanly; otherwise it reports "no longer applies" (spec US3a.6).
  - "Reject all of this turn" applies to every file, newest turn first.
  - Changes made outside `fs/write` are captured by snapshot, as in Athas's `edit_capture.rs`:
    - On a tool call of kind edit, delete or move, Coris reads the target files' text when the call starts (from `locations`, or from the diff paths).
    - When the call completes, it diffs that text against the disk.
    - A call that arrives already completed is diffed against the `Diff.old_text` the agent sent.
  - Unreviewed changes count as kept when the next turn starts (US3a.7).
- **Rationale**: the agent can build and run tests on its edits; the user reviews at their own pace. The approach works the same whichever agent and mode, and covers edits the adapter writes itself, where the earlier write-gate design could not.
- **Rejected**: holding each write until Accept (the earlier plan). It overrides the user's choice of an "accept edits" mode, stalls the agent on every file, and still misses edits written outside `fs/write`.

## R6. Modes, models and the composer

- **Decision**:
  - The modes come from `session/new` and are changed with `session/set_mode`.
  - The model is the `config_options` entry with id `model`, changed with `session/set_config_option` (both clients). The control is hidden when there is none.
  - `current_mode_update` and `config_option_update` keep the controls in step.
  - A session starts in the agent's current mode; Coris picks no mode for the user.
  - A mode that skips permissions (`bypassPermissions`, or a name with "bypass" or "yolo") is listed last, in `danger`, and needs confirmation once per session.

## R7. Restoring and resuming sessions (FR-008a, FR-018)

- **Decision**, following Athas (Zed keeps only metadata and re-reads the agent's replay):
  - **Saved** in the state database (`agent_session(workspace_key, id, position, json)`): the transcript, the agent's session id, modes and config. Writes are debounced to 800 ms and run on the background executor (Athas session_view.rs:3983).
  - **Restored**: shown at once from that copy (SC-011). No process starts.
  - **Resumed** on the first message or Reconnect:
    - with `loadSession`, call `session/load` and **drop** the replayed history (Athas client.rs:827-839);
    - else, if offered, call `session/resume` (Zed's order, conversation_view.rs:1454);
    - else show "cannot continue", and Start new conversation.
    - If `session/load` fails, show a notice and start a new conversation with the transcript kept (Athas `context_lost`).
- **Rationale**: the chat appears instantly and without a round trip. Replaying history costs no tokens, but showing our copy is faster and does not depend on the agent replaying faithfully.

## R8. Conversation model and streaming

- **Decision**: `Conversation::apply(update) -> Vec<Change>` is a pure reducer. Each merge rule comes from Zed's or Athas's:
  - **Agent and thought chunks** append to the last entry of the same kind when the `messageId` matches, or when there is none and nothing else came between them. A chunk whose id matches an earlier message, interrupted by a tool call, goes back into that message, but never across a user prompt (Athas thread.rs:836-879).
  - **User chunks** echoed back by the agent are dropped when they match the prompt just sent (Zed 5233). During a load replay they are dropped with everything else (R7).
  - **`tool_call`** is an **upsert**. A known id replaces the fields it carries and keeps the output gathered so far (Athas 892-930). **`tool_call_update`** patches only the fields present and creates a placeholder for an unknown id (Zed 6524, Athas 934).
  - **`plan`** replaces the plan. `plan_update` and `plan_removed` are applied in place, since the 1.25 schema has them.
  - **Content blocks** other than text become one-line placeholders.
  - **Kind → verb**: read→Read, edit→Edit (Create when there is no old text), delete→Delete, move→Move, search→Search, execute→Run, fetch→Fetch, think→Think, anything else→Other.
- **UI**:
  - One `gpui::list` state per session (virtualised, variable height).
  - Markdown is rendered by `gpui-component`'s `TextView`, re-parsed only for the entry that changed.
  - Events are coalesced to one update per frame, and streamed text is buffered per frame as Zed does (5973).

## R9. Process lifecycle, errors and stderr

- **Start**:
  - Spawn the process, then run `initialize` **racing the process exit**. If the exit comes within 250 ms of an initialize error, the exit status and its stderr win the report (Zed runtime.rs:131-164).
  - No hard timeout. After 20 s, show "Still starting…" with Cancel (Athas shows a marker at 20 s; Zed has no timeout).
  - Check the protocol version: anything other than v1 is refused with a clear message.
- **stderr**: a 200-line ring per process, in memory only. A failure shows the line that names an error or a failed login, else the last 20 lines (Athas `relevant_stderr`).
- **Stop sequence** (Athas process.rs:121-149): close stdin, SIGTERM to the process group, wait 2 s, then SIGKILL. On Windows, `kill()`.
- **Idle stop**: an agent with `loadSession` and no live turn for 30 minutes is stopped, checked every 60 s (Athas). Its sessions stay Idle and reconnect on demand (US5.10).
- **Crash** (connection closed or process exited):
  - every pending request of that process fails;
  - the sessions' turns end with a notice and the stderr hint;
  - the next prompt restarts the process and resumes each session through R7 (Athas session_view.rs:2428; Zed's recovery).
- **Cancel**:
  - send `session/cancel` and mark pending permissions `Cancelled`;
  - an "aborted"/"cancelled" error after a cancel counts as `StopReason::Cancelled` (Zed `suppress_abort_err`, for Gemini);
  - if the agent has not answered after 10 s, Coris ends the turn as cancelled itself (Athas).
- **Auth**:
  - Methods of type terminal open the agent's login command in a terminal tab (both clients).
  - `authenticate` is sent only for a method the user picked. A secret is never sent (Principle IV).
  - An `auth_required` error shows the agent's message with the login choices.
- **Malformed input**:
  - A non-JSON line is logged to the traffic log (R16) and skipped.
  - An unknown update kind is dropped.
  - Unknown agent→client methods get `-32601` and bad params get `-32602` (Athas, and the SDK's defaults).
  - The session fails only when the connection itself breaks. This is gentler than the earlier plan and matches both clients.

## R10. Diffs

- **Decision**: `coris_git::diff_texts(path, old: Option<&str>, new: Option<&str>) -> FileDiff`, built with `git2::Patch::from_buffers`, with `side = DiffSide::Proposed`.
  - It is used by the permission card's diff, the inline diff under an edit line, the review tab, and Reject (which computes reverse hunks).
  - The review tab reuses the diff view of `021`, adding Keep and Reject per hunk and per file.

## R11. Worktrees and branch names

- **git side** (`coris_git`, run through `run_git` after the trust check of `004` FR-019):
  - `add_worktree(path, branch, base)` runs `git worktree add -b <branch> <path> <base>`. If it fails after the branch was created, that branch is deleted (FR-013).
  - `remove_worktree(path)` checks status first and refuses a dirty worktree (US4.8).
  - `worktrees()` and `default_branch()` read through `git2`.
- **Naming** (`coris_agent::worktree`, pure):
  - `suggest_branch(prefix, task, taken)`: the kebab-case of the task's first words, at most 40 characters after the prefix, made unique with `-2`, `-3`…; `session-<n>` for an empty task. No model call is involved (FR-018).
  - `worktree_dir(location, folder, branch)` gives `<location>/<folder>-<branch with / as ->`.
- **Orchestration**: `coris_ui`, on the background executor.
- **Note**: neither reference gives agents a worktree (Athas has `version_control/git/worktree.rs` but does not use it for agents). This part is Coris's own, as the milestone asks.

## R12. Registry, installation and detection (Athas)

- **Settings**:
  - `[agents.<id>]` (name, `acp`, `cli`, `env`) is read **from the user layer only** (Principle III: an agent entry is a command Coris runs).
  - `[sessions]` (default agent, run in, worktree location, branch prefix) is read from every layer, with the defaults of `014`.
- **Built-ins** carry an install recipe:
  - Claude Code: the npm package `@agentclientprotocol/claude-agent-acp` at a pinned version, run through its `claude-agent-acp` bin.
  - Codex: the npm package `@agentclientprotocol/codex-acp`, pinned.
  - The CLI commands `claude` and `codex` are used for "Open in terminal" and for login.
- **Finding a command**, in order (Athas `agents.rs:224-258`, without its `--version` probe, which would run code):
  1. `<data>/agents/<id>/node_modules/.bin/<bin>`, installed by Coris at the pinned version;
  2. the bin on the login `PATH`;
  3. `npx -y <package>@<pinned>` when `npx` exists, marked "fetched on first start".
  - Otherwise the agent is "Not installed".
- **Install**: only on the user's click. It runs `npm install --prefix <data>/agents/<id> <package>@<pinned> --no-audit --no-fund` with the user's `npm`, and its progress shows in the card. A failure shows npm's last lines. Athas can also download its own Node; that is a later refinement.
- **Rationale**:
  - A local install starts in well under a second.
  - `npx` checks the registry on every start, needs the network and resolves versions as it goes.
  - Pinning gives every user the adapter Coris was tested with (Athas pins a floor, Zed uses versioned install directories).
- **Updating** the pinned versions is a code change, reviewed like any dependency bump.

## R13. Environment and variables agents start with

- **Login `PATH`**: `coris_terminal::login_environment()` runs the resolved login shell once, in the home directory (never in a workspace folder, so no folder hook can run), as `<shell> -l -c 'env -0'` with a 2 s timeout and no TTY (Athas `exec_path`: 2 s, `-ilc`; we avoid `-i`, which can print or wait for input), and caches the result.
  - From it Coris takes **PATH** and the locale variables. Athas takes only PATH.
  - It appends the usual user bin directories that exist: `~/.local/bin`, `~/.volta/bin`, `~/.bun/bin`, `~/.npm-global/bin`, `/opt/homebrew/bin`, `/usr/local/bin`. This is Athas's list, minus `~/.cargo/bin`, which no agent needs.
  - On failure it falls back to Coris's own environment.
- **Per agent**:
  - `NO_BROWSER=1` (Zed), so that a login asks in the terminal instead of opening a browser from the background.
  - For Claude Code, `ANTHROPIC_API_KEY=""` (Zed custom.rs:236), so that the login of the user's `claude` CLI is used rather than a key that happens to be in the environment.
  - Then the user entry's `env` on top, which can set either back.
  - Proxy variables pass through unchanged from the login environment.
- No value is logged (FR-015). The traffic log (R16) redacts the values of `env` and anything that looks like a token.

## R14. Spending no agent tokens Coris does not need (FR-018)

| Where tokens could leak | Decision |
|---|---|
| Session titles, branch names, turn summaries | Taken from the task text and the tool calls; no prompt to the agent (R11) |
| Context added to prompts | None: the prompt is exactly what the user typed. No open files, diagnostics or git status are attached automatically. Attachments are out of scope |
| Restoring a chat | Shown from Coris's copy (R7). `session/load` only restores the agent's own state and sends no model request |
| Reconnecting after a crash or idle stop | `session/load` / `session/resume`. History is never re-sent as a prompt |
| Rejecting an edit | Changes the disk only. The agent is not told and no follow-up prompt is sent (US3a.5) |
| Permission answers, mode and model changes | Protocol messages, not prompts |
| A second session | Starts with `session/new` on the running process: no warm-up prompt |

## R15. Look and feel (spec, Look and feel; FR-019)

The design screens decide layout and tokens. Where they are silent, the chat follows the interaction patterns of Claude Code for VS Code, built with Coris's own theme, type and icons, and none of its assets:

| Element | Pattern |
|---|---|
| User message | Soft bubble on `selected`, right-aligned, max 520 wide (`MESSAGE_MAX_WIDTH`) |
| Agent reply | Unframed Markdown, line height 1.6, code blocks on `sunken` with a copy button that appears on hover |
| Streaming | A caret at the end while text grows; text is buffered per frame so it grows smoothly, not in bursts |
| Tool call | One line, 32 high (`CARD_ROW_HEIGHT`, as the design): a state glyph (subtle spinner, ✓, ✕, –), the verb in `foreground-bright`, the target in the code font and `muted`, and the result on the right (`+n −m`, "exit 1", "12 matches"). Click expands the output. Consecutive calls stack without dividers inside one quiet frame |
| Edit | An inline unified diff under its line, at most 12 lines, with "Show full diff" |
| Thought | One muted line, "Thought for 4s", with a chevron, collapsed |
| Plan | A checklist with ○ / ◐ / ✓ ticks, updated in place, with done items struck through in `muted` |
| Permission | An inline card at the bottom: the command in a code block, or the diff; buttons with number hints (1 Allow once · 2 Always allow … · 3 Deny); ⏎ and Esc |
| Turn summary | "3 files changed +42 −7 · Review · Keep all · Reject all" |
| Composer | One rounded field with its controls inside its bottom row; Send becomes Stop; Esc stops |
| Motion | 120 ms fades for expand and collapse; no layout jump while streaming |

New sizes go into `theme.rs` (FR-017). Every departure from the screens is recorded under Deviations.

## R16. Traffic log (Zed, Athas)

- **Decision**:
  - A per-process ring of the last 2,000 lines in and out, plus stderr, kept in memory and never saved.
  - Values of `env`, and strings that look like tokens (long base64/hex, `sk-…`, `Bearer …`), are redacted, as in Athas's `traffic.rs`.
  - The session menu offers "Show ACP log", which opens a read-only tab of the log.
- **Rationale**: debugging a misbehaving adapter is otherwise blind. The ring costs a few hundred KB.
