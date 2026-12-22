# Quickstart: check the adapter updates by hand (061)

Contracts: [adapter-folder.md](./contracts/adapter-folder.md). Types: [data-model.md](./data-model.md).

## Prerequisites

- `npm` and `curl` on the login `PATH`; network to `registry.npmjs.org`.
- A Coris build from this branch, run from the app bundle or AppImage, or from source. A source
  build makes no automatic check, so step 2 needs "Check now".

## Automated checks

```sh
cargo test -p coris_agent adapters        # offer, active version, folder checks, cleanup, PATH version
cargo test -p coris_workspace state       # schema 9, adapter_state round trip
cargo test -p coris_ui adapter            # Settings › Agents rows, confirm dialog, picker label, gate
```

The registry and `npm` are closures in tests. No test uses the network.

## Manual walk-through

1. **Start from the pin.** Remove `<data>/agents/claude-code`, open Settings › Agents, press
   Install on Claude Code. Expected: the row reads "Installed by Coris · 0.117.1" and
   `<data>/agents/claude-code/0.117.1/` exists.
2. **See the newer release.** Press "Check now". Expected: "0.119.0 available" (or the current
   `latest`) and "Update". `<data>/agents/claude-code` is unchanged.
3. **Update while a session runs.** Start a Claude Code session, then press Update, then Install.
   Expected: progress, then "Installed by Coris · 0.119.0 · Used from the next session". The
   running session keeps working and `0.117.1/` stays while its process runs. After that process
   stops, only `0.119.0/` is left. A new session's model list comes from the new adapter.
4. **Cut-off install.** Press Update and quit Coris during the install. Expected: on the next
   start the agent still starts with the previous version, and no `.part` folder is left.
5. **Way back.** Row menu → "Use pinned version (0.117.1)" → Install. Expected: the next session
   uses 0.117.1. "Check now" offers nothing until a release newer than 0.119.0 appears. `0.119.0/`
   is gone as soon as no running adapter uses it.
6. **Gate.** Turn "Install updates automatically" Off in Settings › General and restart. Expected:
   no request to `registry.npmjs.org` until "Check now" (watch with `lsof -i` or a proxy).
7. **Search path.** `npm i -g @agentclientprotocol/claude-agent-acp@0.117.1` and remove the
   managed folder. Expected: "On your search path · 0.117.1", no Update button.
