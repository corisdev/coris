# Feature Specification: Update the built-in agents' adapters without a new Coris

**Feature Branch**: `feat/061-adapter-updates` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented

**Input**: User description: Check for and install newer ACP adapters of the built-in agents (Claude Code: `@agentclientprotocol/claude-agent-acp`, Codex: `@agentclientprotocol/codex-acp`) without rebuilding Coris. Today the adapter versions are pinned in code and the managed install goes into Coris's data folder with `npm`; the adapter is found in the order managed → search path → pinned `npx`. When Anthropic ships a new model (for example Opus 5.6), the user waits for a new Coris. Wanted: Coris checks the npm registry for an adapter newer than the one installed, tells the user (agent picker / settings), and installs only when the user confirms; it never installs npm code the user has not agreed to. The version pinned in code stays the default and the minimum; the user can go back to it. No credentials stored. macOS and Linux, nothing that makes Windows harder.

**Design reference**: `../shoal-design` at `f57d32b`. `screens/Settings.dc.html`, Settings › Agents: the agents table (name, chat command, CLI command, "Found" / "Not found", Edit). The design does not draw an adapter version or an update yet; this feature adds text and one button to the existing table row (Deviations).

## Clarifications

### Session 2026-12-22

- Q: Why is this needed? → A: the model list in a chat comes from the agent's adapter, and the adapter brings its own copy of the agent's SDK. A new model reaches Coris only through a newer adapter, and today that needs a new Coris (`027` FR-002: "at a version pinned by Coris").
- Q: Does Coris ever install an adapter on its own? → A: no. A check only reads the registry; installing always needs the user's click on a version that is named on screen (constitution III, "never run code the user did not agree to").
- Q: Which adapters does Coris update? → A: the ones Coris decides on: its managed install, and a built-in it runs through the pinned `npx`, for which the update makes a managed install (found while building: without this, a user who never pressed Install would never see an update). An adapter found on the search path belongs to the user (their own `npm -g`, Homebrew, …) and is shown with its version, never changed. The `npx` fallback itself stays pinned.
- Q: Which versions count as newer? → A: final releases newer than the installed one. Pre-releases (`-preview.N`, `-beta.N`, …) are never offered.
- Q: Are older versions kept after an update? → A: no, to save disk space: only the version in use stays (FR-013). Going back to the pinned version therefore installs it again and needs the network, unless `npm` still has it cached.
- Q: What happens when a newer Coris pins a version above the one the user installed? → A: the pin is the minimum: Coris uses the pinned version, and the user's choice is dropped (FR-008).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See that a newer adapter exists and install it (Priority: P1)

The user reads that a new Claude model is out. In Settings › Agents, the Claude Code row says "Installed by Coris · 0.117.1 · 0.119.0 available" with an "Update" button. They press it, the new adapter installs with progress shown, and the next Claude Code session offers the models the new adapter knows.

**Why this priority**: it is the problem reported: a new model is announced and Coris cannot use it until a new Coris is released.

**Independent Test**: with a fake registry that lists a version above the pinned one, open Settings › Agents, press "Update", then start a session: the managed adapter reports the new version and no request to the registry or `npm` was made before the click except the version check.

**Acceptance Scenarios**:

1. **Given** a managed Claude Code adapter at the pinned version and a newer final release on the registry, **When** a check runs, **Then** the Claude Code row in Settings › Agents shows "Installed by Coris · <installed> · <newer> available" and an "Update" button, and the agent's row in the Agent picker shows "Update available".
2. **Given** "Update" on a row, **When** the user presses it, **Then** a confirmation names the package, the version it installs and the version it replaces, with "Install" and "Cancel"; nothing is downloaded before "Install".
3. **Given** the user confirms, **When** the install runs, **Then** the row shows the progress and, on success, "Installed by Coris · <newer>"; on failure the row shows the reason and the last lines of the installer's output, and the adapter in use is unchanged.
4. **Given** the managed adapter is already the newest final release, **When** a check runs, **Then** the row shows only "Installed by Coris · <version>" with no "Update".
5. **Given** a session of that agent is running when the update finishes, **When** the update finishes, **Then** the running process is not stopped; the new adapter is used the next time the agent's process starts (a new session, Reconnect, or after the idle stop of `027` FR-004), and the row says "Used from the next session" until then.
6. **Given** an update succeeded, **When** no running session uses the previous adapter, **Then** its files are deleted at once; when one does, they are deleted as soon as that agent's process stops. Only the version in use takes disk space.

---

### User Story 2 - Go back to the version Coris pins (Priority: P1)

A newer adapter breaks something (it fails to start, or the chat misbehaves). The user returns to the version this Coris was tested with.

**Why this priority**: installing untested code is only safe if the way back is one click; without it, Story 1 can leave the user with a broken agent.

**Independent Test**: after an update, choose "Use pinned version"; the next start of the agent uses the pinned version and the row shows it.

**Acceptance Scenarios**:

1. **Given** a managed adapter above the pinned version, **When** its row in Settings › Agents renders, **Then** it has a button "Use pinned version (<pinned>)".
2. **Given** the user chooses it, **When** the install finishes, **Then** the managed adapter is the pinned version, the newer version is not offered again until a version newer than it appears, and the next start of the agent uses the pinned one.
3. **Given** an updated adapter that fails to start, **When** the session shows "Failed" (`027` User Story 1, scenario 11), **Then** next to "Retry" it offers "Use pinned version".

---

### User Story 3 - Coris checks without being asked, within the user's update choice (Priority: P2)

The user does not have to remember to look. Coris checks the registry in the background on the same schedule as its own updates and only when the user allows Coris to check for updates; "Check now" in Settings › Agents always works.

**Why this priority**: Story 1 works with "Check now" alone; the background check only spares the user a click.

**Independent Test**: with "Check for updates automatically" Off (`045` FR-002), no request to the registry is made until "Check now" is pressed; with it On, one request per built-in agent is made after start and not again within the interval.

**Acceptance Scenarios**:

1. **Given** "Check for updates automatically" On, **When** Coris has been open 10 seconds and no adapter check was made in the last 24 hours, **Then** Coris asks the registry for the newest release of each built-in adapter that is managed or run through `npx`.
2. **Given** the switch Off, **When** Coris runs, **Then** it makes no adapter check on its own.
3. **Given** Settings › Agents, **When** the user presses "Check now", **Then** each built-in adapter is checked at once, whatever the switch says, and the result replaces the rows' text.

---

### User Story 4 - Know what is actually running (Priority: P3)

The user sees which adapter each agent uses and where it comes from, so a question like "why is there no Opus 5.6" can be answered from Coris.

**Why this priority**: helpful for diagnosing; no new capability.

**Independent Test**: with one agent managed, one on the search path and one through `npx`, Settings › Agents shows each row's source and version.

**Acceptance Scenarios**:

1. **Given** an agent's row, **When** it renders, **Then** under the command it shows the adapter's source and version: "Installed by Coris · <version>", "On your search path · <version>" (or "On your search path" when the version cannot be read without running it), or "Fetched with npx · <pinned>".
2. **Given** an agent found on the search path, **When** a newer release exists, **Then** the row shows no "Update" button; when the version is known and older than the pin, it says "Older than the version Coris pins (<pinned>)".

### Edge Cases

- Offline, registry unreachable or rate limited: the background check says nothing; "Check now" says it could not check. No retry loop; the next check is at the next interval.
- `npm` missing: the check still works (it reads the registry only), and "Update" is disabled with "npm not found", as "Install" is today (`027` User Story 1, scenario 3).
- An install cut off (Coris quits, disk full, network lost): the adapter in use stays as it was; a half-written install is never used.
- Two windows press "Update" for the same agent: one install runs; the other window shows its progress.
- The registry lists a version whose package name or binary does not match the built-in's: it is not installed, and the row shows the reason.
- The user added their own agent with the id of a built-in (`027`, user agents replace built-ins): Coris neither checks nor offers updates for it.
- A newer Coris pins a version above the one the user installed: the older install is no longer used and the agent is found as if Coris had installed none: search path, then the pinned `npx`, else "Install" as for a first install. Nothing is installed without a click.
- A newer adapter needs a newer ACP than Coris speaks: it fails to start like any adapter (Story 2, scenario 3).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST be able to read, for each built-in agent, the newest final release of its adapter package from the npm registry, without running `npm` or any downloaded code. Core tests with a fake registry: newer, equal, older, pre-releases only, malformed answer, unreachable.
- **FR-002**: Versions MUST be compared as semantic versions; pre-releases MUST NOT be offered. Core tests.
- **FR-003**: An adapter MUST be installed or changed only after the user confirms a dialog that names the package, the version installed and the version replaced. No setting, check or start of an agent installs one (constitution III).
- **FR-004**: An install MUST be prepared next to the managed adapter in use and replace it only once complete, so a failed or cut-off install leaves the adapter in use unchanged. Core tests: success, failure, interruption.
- **FR-005**: Updates MUST be written only to the managed install in Coris's data folder. They MUST be offered for a managed adapter and for one run through the `npx` fallback; an adapter on the search path MUST NOT be changed or offered an update, and the `npx` fallback MUST stay at the pinned version.
- **FR-006**: The order in which an adapter is found MUST stay managed → search path → pinned `npx` (`027` FR-002); this feature changes only which version the managed install holds.
- **FR-007**: A running adapter process MUST NOT be stopped by an update; the new version MUST be used from the next start of that agent's process.
- **FR-008**: The pinned version MUST be the minimum: a managed adapter older than the pin MUST be treated as needing install, and "Use pinned version" MUST return the managed install to the pin. The version the user declined with "Use pinned version" and the time and result of the last check MUST be kept in the state database, not a settings layer (a machine fact, like `045` FR-008); the version in use is read from the installed adapters themselves.
- **FR-009**: The background check MUST be gated by "Check for updates automatically" (`045` FR-002, renamed by `047`), be off in a build from source, run at most once per 24 hours per agent, start no earlier than 10 seconds after launch, and never block the window. "Check now" in Settings › Agents MUST check at once regardless of the switch. Core tests for the gate and the interval.
- **FR-010**: Settings › Agents MUST show, per built-in agent, the adapter's source and version, "<newer> available" with "Update" when FR-001 finds one that FR-005 allows, progress while installing, and the failure reason with the installer's last output lines; the Agent picker MUST show "Update available" on that agent. Window tests for the row states and the confirmation.
- **FR-011**: No credential MUST be read, stored or sent: the registry is read anonymously, and the install uses the user's own `npm` with its own configuration, as the first install does.
- **FR-012**: Paths and commands MUST be built with the platform's path and process facilities; nothing may assume a Unix shell or separator.
- **FR-013**: After a successful install or return to the pin, Coris MUST delete every other version of that adapter from its data folder, the pinned one included, except one a running process of any window was started from; that one MUST be deleted when the process exits, or at the next start of Coris. A failed install MUST delete nothing but its own unfinished files. Core tests: unused, in use, after exit, failed install, leftovers at start.

### Key Entities

- **Adapter release**: a package name and a final version published on the registry.
- **Managed adapter**: the adapter Coris installed in its data folder for one built-in agent: its version, and whether the user chose it above the pin.
- **Adapter check**: when each built-in was last checked and the newest final release found then (state database).

## Deviations

- Changes `027` FR-002 ("installing an adapter MUST happen only on the user's click, at a version pinned by Coris"): the click may now install a newer version than the pin; the pin becomes the minimum and the way back.
- Extends `045` FR-002: the switch (named "Check for updates automatically" since `047`) now also gates the adapter check. It still never installs an adapter (FR-003).
- Settings › Agents gains a source and version line, "Update", "Check now" and "Use pinned version", which `Settings.dc.html` @ `f57d32b` does not draw.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: When a new adapter release is published, a user with the background check on sees it in Coris within 24 hours, and can be using it two clicks later, without a new Coris.
- **SC-002**: Coris installs no adapter version the user did not confirm: zero installs without a confirmation across all tests.
- **SC-003**: A failed or interrupted update leaves the agent startable with the adapter it had before, every time.
- **SC-004**: Returning to the pinned version takes one click and one confirmation.
- **SC-005**: With the update switch Off, Coris makes no request to the registry until the user presses "Check now".

## Assumptions

- The built-in adapters are published on the public npm registry and are readable without an account; a user's private registry configuration is honoured by `npm` at install time but not by the check.
- A newer adapter release is normally compatible with Coris's ACP client; when it is not, it fails to start and Story 2 is the remedy. Coris does not try to predict compatibility.
- The models an agent offers come from its adapter and the agent's own service; this feature makes newer adapters reachable but cannot add a model the adapter does not yet know.
- Release notes are not shown; the confirmation names the version, and the user can read the package's page outside Coris.
- Custom agents added in settings are out of scope; their commands belong to the user.
