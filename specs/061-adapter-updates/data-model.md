# Data model: Update the built-in agents' adapters (061)

Core types live in `coris_agent` (module `adapters`), with no GPUI and no protocol type. The
state row is stored by `coris_workspace::state` as JSON, like `update_state` (`045`).

## InstallRecipe (existing, `coris_agent::lib`)

`{ npm_package, version, bin }`. `version` is the **pin**: the minimum and the way back. No new
field.

## InstalledAdapter

| Field | Notes |
|---|---|
| `version: Version` | read from the folder's `node_modules/<pkg>/package.json` |
| `dir: PathBuf` | `<data>/agents/<id>/<version>/`, or the old `<data>/agents/<id>/` |
| `program: PathBuf` | `node_modules/.bin/<bin>` (with the Windows extensions of `candidates`) |

Valid only when the bin is executable and `package.json` names the built-in's package and the
same version as the folder name (the old layout has no version in its name).

## AdapterState (stored, one per built-in)

| Field | Notes |
|---|---|
| `checked_at: Option<i64>` | ms since the epoch of the last successful check |
| `latest: Option<Version>` | `latest` dist-tag at that check, final releases only |
| `declined: Option<Version>` | set by "Use pinned version"; cleared when an install of a newer version succeeds |

Table `adapter_state (agent_id TEXT PRIMARY KEY, json TEXT NOT NULL)`, schema version 10.

## AdapterSource (what the Settings row says, FR-010 / US4)

| Variant | Row text |
|---|---|
| `Managed { version }` | "Installed by Coris · <version>" |
| `Path { version: Option<Version> }` | "On your search path · <version>" or "On your search path"; plus "Older than the version Coris pins (<pin>)" when known and older |
| `Npx` | "Fetched with npx · <pin>" |
| `Missing` | "The adapter is not installed" |

## Offer (derived, never stored)

`AdapterInfo::offer(state) -> Option<Version>`: `state.latest` when the source is `Managed` or
`Npx`, `latest` is above the version in use (the pin for `Npx`), and `latest > declined` (if any). Pure function; core tests cover newer,
equal, older, declined same, declined older, pre-release, no check yet.

## Active managed version (derived)

`active(installed, pin, declined) -> Option<InstalledAdapter>`: the highest installed version
`>= pin` and `!= declined`. A declined version equal to the pin is ignored: a newer Coris may pin
the very version the user once declined. `None` makes `resolve_acp` fall through to the search path, then
`npx` (unchanged order, FR-006).

## Install job states (UI model, per built-in, app-wide)

```text
Idle ──Update/confirm──▶ Installing ──ok──▶ Idle (registry rebuilt; "Used from the next session" while an older process runs)
                              └──err──▶ Failed(reason, last output lines) ──Update──▶ Installing
Idle ──Check now──▶ Checking ──▶ Idle (state saved) | CheckFailed(reason, shown only for Check now)
```

## Cleanup

`retire(id, declined, in_use)`, for one built-in: rename to `.<version>.old`, and return for
deletion in the background, every version folder other than the active one, and the old `<id>/node_modules` once a versioned folder is active, except folders in `in_use`.
`in_use` is the set of adapter folders that running processes of any window were started from.

| When | `in_use` | Also |
|---|---|---|
| an install or "Use pinned version" succeeded | the running processes' folders | |
| an adapter process of that agent exits | the folders of those still running | |
| app start, before any adapter starts | empty | deletes `.*.part` and `.*.old` (`leftovers`); not in a build from source |

With no active managed version nothing is deleted but the leftovers. Errors are ignored (the next
cleanup tries again).
