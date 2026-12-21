# Quickstart: validating 056

Prerequisites: Docker (or Podman), a Linux x86_64 desktop VM (Ubuntu 24.04
with GNOME, Fedora 43 with GNOME or KDE), a Mac, `shellcheck`.

1. **Gates** — `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. **Install kind** — `cargo test -p coris_workspace updates::install`: the
   table covers `coris.app/bin/coris` writable and read-only, a flat folder, a
   `/usr/bin` binary, the marker, a link resolved to the folder, macOS
   unchanged (contracts in data-model.md).
3. **Staging** — `cargo test -p coris_workspace updates::apply`: a tarball
   built in the test stages, swaps and rolls back as a folder; a tarball with
   two top entries, no `bin/coris`, a non-executable `bin/coris` or the wrong
   `--version` is refused and leaves no staging folder.
4. **Script lint** — `shellcheck assets/site/install.sh`.
5. **Script, Linux, local** — build a tarball like the release
   (contracts/release-assets.md) and `SHA256SUMS.txt`, then
   `scripts/check-install.sh <version> dist`: passes in `ubuntu:24.04` and
   `fedora:43`. Edit one byte of the tarball: the check sees
   "checksum mismatch" and an existing install untouched.
6. **Script, Linux desktop** — in the VM as a normal user:
   `CORIS_CHANNEL=preview sh install.sh` (or the live command once deployed).
   Coris is in the launcher with its icon, opens from there and from
   `coris` in a new terminal; no `sudo` prompt; nothing changed outside
   `$HOME` (`sudo find / -xdev -newer <stamp> -not -path "$HOME/*"` shows only
   system noise). Run again: replaced, entry still works.
7. **Self-update, Linux** — install release N with the script, publish a
   test release N+1 (or point the model at a local release list as in `045`
   quickstart), press Update in Coris: it restarts as N+1 from
   `~/.local/coris.app`, no `coris.app.previous` remains, the launcher entry
   opens N+1. Make `~/.local` read-only and start Coris: it only announces.
8. **Script, macOS** — on an Apple silicon and an Intel Mac:
   `CORIS_CHANNEL=preview sh install.sh`; Coris opens from Launchpad without a
   warning and from `coris`; then Update works as before (`045` quickstart).
9. **Release** — push a test tag on a fork: the draft holds exactly the files
   of contracts/release-assets.md; the job ran `check-install.sh`; after
   publish, `pages.yml` deployed and `curl -fsSL https://<owner>.github.io/coris/install.sh`
   equals `assets/site/install.sh`; the old `apt/` and `rpm/` paths answer 404.
10. **Maintainer** — delete the `PACKAGE_SIGNING_KEY` repository secret.
