# Research: Update the built-in agents' adapters (061)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

## R1. Where the newest version comes from: the `latest` dist-tag, through `curl`

**Decision.** One anonymous GET per built-in to
`https://registry.npmjs.org/-/package/<scope>%2f<name>/dist-tags` with the `curl` CLI (10 s
limit, `-fsSL`, no header but `Accept: application/json`), as `045` does for GitHub (`045` R3).
The answer is a small object (`{"latest":"0.119.0","preview":"0.118.2-preview.8"}`, about 50
bytes); Coris reads `latest` only. A `latest` that is not a valid semantic version, or that
carries a pre-release part, is ignored (FR-002).

**Why.** `latest` is the tag the publisher moves to a final release; the other tags
(`preview`, `beta`) are exactly what the spec excludes. The document is tiny, so the check costs
nothing measurable, and `curl` is what Coris already uses for every request it makes, so no HTTP
or TLS stack is added (constitution VI).

**Alternatives.** The full package document (1.8 MB for `claude-agent-acp`) or its abbreviated
form (`Accept: application/vnd.npm.install-v1+json`, 770 KB): lists every version, but Coris needs
only the newest final one. `npm view <pkg> version`: runs `npm` and the user's npm configuration
for a read, which FR-001 rules out, and fails without `node`. A private registry from the user's
`.npmrc` is not read by the check (spec Assumptions); `npm` still honours it at install time.

## R2. Version order: `semver` in `coris_agent`

**Decision.** `coris_agent` takes `semver` (already pinned in `[workspace.dependencies]` for
`045`). Pin, installed, newest and declined versions are `semver::Version` inside the crate;
the public API exposes them as `semver::Version` too (it is not a protocol type; constitution V
does not apply).

**Alternatives.** Comparing strings: wrong for `0.9` vs `0.10`. Hand-written triple compare:
duplicates a dependency the workspace already has.

## R3. Install layout: one folder per version, switched by rename

**Decision.** A managed adapter lives in `<data>/agents/<id>/<version>/` (an npm prefix:
`node_modules/.bin/<bin>`). An install runs `npm install --prefix <id>/.<version>.part
<pkg>@<version> --no-audit --no-fund`, checks that
`node_modules/<pkg>/package.json` names that version and that the bin is executable, then renames
`.<version>.part` to `<version>` (same file system, so the switch is one step). The managed
command is the highest installed version that is at least the pin and is not declined (R4).

The layout of today, `<data>/agents/<id>/node_modules/`, is read as one more installed version
(the version in its `package.json`); it is never written again and is removed by the cleanup
once a versioned folder is in use.

**Why.** FR-004 (an install never damages the adapter in use) and FR-007 (a running process keeps
running): a process started from `<id>/0.117.1/` never sees its files change, because an update
writes only into a new folder. A cut-off install leaves only a `.part` folder, which is never
used and is removed at the next start.

**Cleanup.** Only the active version is kept, so an agent takes the space of one adapter. Right
after an install succeeds (and after "Use pinned version"), Coris removes every other version
folder of that agent, the pin's included, and the layout of today. A folder that a running
adapter process of any window was started from is left alone and removed when the last such
process exits. One version takes about 420 MB (`claude-agent-acp` 0.119.0 on macOS), so deleting
is slow: a folder is first renamed to `.<version>.old`, which no lookup reads, then deleted on a
background thread. The same cleanup runs at app start, before any adapter starts, and also
removes the `.part` and `.old` folders a crash or a failed delete left behind. A build from source
skips the one at start: it may share the data folder with an installed Coris that is running. An install that fails
removes only its own `.part` folder.

The price is that going back to the pin downloads it again (R4); npm's own cache usually has it.
Keeping the pin's folder as well would make that instant, at the cost of a second full copy of the
adapter all the time.

**Alternatives.** Installing in place over `<id>/node_modules`: npm rewrites files under a running
process, and a failure leaves a mix. Rename the old folder away and the new one in: breaks the
lazy `require`s of a process still running from it. A symlink `current → <version>`: one more
moving part, and symlinks are awkward on Windows.

## R4. "Use pinned version": a declined version in the state database

**Decision.** Choosing "Use pinned version" records the managed version above the pin as
*declined* for that agent, after installing the pin with the same confirmation (its folder is
normally gone, R3; when it is still there nothing is downloaded). If that install fails, nothing
is declined and the version in use stays. Declined versions are skipped when choosing the managed
command and removed by the cleanup of R3. A version is offered only when it is newer than both the active version and
the declined one, so the same release is not offered again (spec US2 scenario 2), while a later
release is.

The state is one JSON row per built-in in a new table `adapter_state` (schema 10), next to
`update_state` of `045`: `{ checked_at, latest, declined }`. It is a fact about this machine, never
a settings layer (FR-008). Which version is active is read from the folders, not stored, so the
database and the disk cannot disagree.

**Alternatives.** Deleting the newer folder at once: a running process may still use it.
Storing the chosen version: duplicates what the folders already say.

## R5. The installed version on the search path, without running it

**Decision.** For an adapter found on `PATH`, resolve the file (following symlinks, as `npm -g`
and Homebrew create them), walk up its parent folders for a `package.json` whose `name` is the
built-in's package, and read its `version`. Not found means "version unknown". Nothing is run
(constitution III; `027` FR-002 finds agents by file checks only).

**Alternatives.** `claude-agent-acp --version`: runs code from wherever `PATH` points.

## R6. When checks run: an app-wide model gated by the `045` switch

**Decision.** A new app-wide GPUI model in `coris_ui` (`AdapterUpdates`, beside `UpdateModel`)
starts after the first window opens. 10 s later, if "Check for updates automatically" is On, it
checks each built-in that is managed or run through `npx` and whose `checked_at` is older than 24 hours, on
the background executor, then again on the same 6-hour tick as `UpdateModel` (each tick still
respects the 24 hours). "Check now" in Settings › Agents checks every built-in at once,
whatever the switch. A build from source follows `045`: no automatic check.

Built-ins on the search path, or missing, are checked only by "Check now", since there is nothing
Coris could update (FR-005).

**Alternatives.** A separate switch: the spec chose to reuse `045`'s, so one place controls every
request Coris makes on its own. Folding into `UpdateModel`: that model is about Coris's own release
and its states (download, verify, swap) do not apply.

## R7. Install and running sessions

**Decision.** `AgentSessions::install_job` gains the version to install and the staging/rename
of R3; the model runs at most one install per agent at a time for the whole app (a second window
shows the same progress, spec Edge Cases). After a successful install every window rebuilds its
`Registry` (as after today's Install), so the next process start of that agent resolves the new
folder. Running processes are not stopped; the row says "Used from the next session" while any
window still runs a process of that agent from an older folder.

## R8. Confirmation and the way back in the UI

**Decision.** "Update" opens the existing confirm dialog (`dialog.rs`) with the package, the new
version and the version it replaces, "Install" and "Cancel". The row has a button "Use pinned
version (<pin>)" when the active version is above the pin. A session that fails to start with a
managed version above the pin adds "Use pinned version" beside "Retry". None of this is drawn in
`Settings.dc.html` @ `f57d32b` (spec Deviations).

## R9. A pin above the installed version

**Decision.** When a newer Coris pins a version higher than every installed, non-declined
version, the managed lookup finds nothing and the agent falls back as today: search path, then
pinned `npx`; if neither, it is "Not installed" with "Install" (pinned). No silent install (spec
Edge Cases).
