# Research: Automatic updates (045)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

## R1. Signature: minisign format, `minisign-verify`

**Decision.** CI signs `SHA256SUMS.txt` with `minisign` (ed25519). The app verifies with the
`minisign-verify` crate against `assets/update/coris.pub` **only** (the test key is never built
into the app: tests pass their own public key as a parameter, and its secret half is not
committed). Until the maintainer commits the real key the file holds the placeholder `UNSET`:
`verify` then returns `KeyNotConfigured` and every install is announce-only, and requires the signed (trusted)
comment to read `coris v<version>` for the offered version.

**Why.** Ed25519 as the spec says, in a format with a maintained signing tool in CI (the `minisign`
package on Ubuntu) and a verifier crate that has no dependencies of its own, so the dependency tree
barely grows. The signed comment binds the signature to one release, so an older signed list cannot
be replayed for a newer version (spec US2). A passwordless ed25519 key (`minisign -G -E -W`; minisign 2 makes SLH-DSA keys without `-E`, which the `minisign` 0.11 of Ubuntu cannot verify) lives in a
repository secret; the app never holds a secret.

**Alternatives.** `ed25519-dalek` with a home-made signature file: more code and a format of our
own to document, for no gain. `ring`: large. Signing each asset (what the Tauri updater does):
works, but the user chose a signed `SHA256SUMS`, and one signature covers every platform's asset.

## R2. Hash: `sha2`

**Decision.** `sha2` 0.10, `Sha256` over the file in 64 KiB reads. Already in `Cargo.lock`
through other crates, so no new code is built.

**Alternatives.** Running `shasum`/`sha256sum`: differs by platform and is one more thing to find
on `PATH`.

## R3. Download: `curl`, progress by file size

**Decision.** `std::process::Command::new("curl")` with arguments (never a shell), as the existing
check does: `-fsSL --max-time` for the list; for an asset, `-fL --max-filesize <cap> -o <name>.part`
with a long `--max-time` (30 min). Progress is the size of the `.part` file over the `size` the
release list gives for the asset; no parsing of curl's output. The cap is 1 GiB (spec edge case).

**Why.** The spec and `014` choose it: no HTTP or TLS stack is built into the app. The proxy and
certificate settings of the system's curl apply to the user's network for free.

**Alternatives.** `ureq`/`reqwest`: a TLS stack and a dependency tree for one download.

## R4. Which asset, by install

**Decision.** Asset names (contract `release-assets.md`): macOS `coris-<v>-macos-<arch>.zip`
(unchanged), Linux `coris-<v>-linux-x86_64.AppImage` (new). The arch comes from
`std::env::consts::ARCH`. A release without this asset, `SHA256SUMS.txt` or its `.minisig` is
announce-only (spec US2).

## R5. Install kind

**Decision.** A pure function of an `InstallProbe { exe, appimage_env, marker_exists, os, writable }`.
In order:
1. `managed-by-package-manager` beside the executable → announce-only, *package managed*.
2. Linux with `APPIMAGE` set to an existing file whose folder passes the write probe → AppImage.
3. macOS with the executable at `<X>.app/Contents/MacOS/<name>` and the folder holding `<X>.app`
   passing the write probe → macOS app. A translocated or disk-image copy fails the probe.
4. Linux with the executable under `/usr` → announce-only, *system package*.
5. Anything else (tarball folder, `target/`, unknown) → announce-only, *other*.

The write probe creates and removes a small file in the folder; `probe` is a parameter so tests
need no real permissions. A build run from `target/` is case 5, which keeps source builds from
replacing themselves.

## R6. Where the user's choices live

**Decision.** State database schema 6: `update_state(id INTEGER PRIMARY KEY CHECK (id = 0), json TEXT)`,
holding `UpdateRecord` (skipped version; dismissed version with its time; failed version; time of the last check).
One row, like `last_window` (`044`). Never a settings layer. A schema 5 database migrates by
`CREATE TABLE IF NOT EXISTS`, as versions 2–5 did; a newer database stays read-only and the
preferences are then not saved.

The setting "Install updates automatically" (the design's label) is a settings key,
`updates.auto_check`, user scope only, default true, beside `updates.channel`. The same row keeps
`last_checked` (Unix ms) for the design's "checked 2 hours ago"; it is state, not a setting.

## R7. The helper

**Decision.** The running executable is copied to `<data>/update/helper` and started as
`helper --update-helper <pending.json>` with a piped stdin that the parent keeps open until it
exits. End of file on that pipe means the parent is gone. `main` handles the flag before any UI
code runs. The new app is started by executing its binary directly (not `open`), so the helper holds
its process handle for the 10-second watch.

**Why.** The helper has to outlive the app it replaces, and on Linux a running AppImage's own
mount disappears when its process ends, so the helper cannot be the file being replaced: it is a
copy. Pipe end-of-file needs no process-id polling and no `unsafe`. Using the same binary means
no second artifact to build, sign or ship.

**Failure rule.** The new app failing within 10 seconds means it exits with a non-zero status or a
signal. A clean exit is the user quitting at once and is not a failure (plan adjustment to the spec).

**Two modes.** `restart` ("Restart to update") starts the new app with `--after-update`
and watches it. `quit` (switch On, the user quit with an update ready) starts nothing: it runs
`launch --version` and rolls back unless the answer is the offered version. That catches a binary
that cannot load or is not the expected build; a version that passes and then fails in its
window code is not rolled back after a quit (the user installs by hand), which is the price of
not starting an app the user just quit.

**Alternatives.** A separate updater binary: another file in every package. Swapping from inside
the app on quit: the app cannot roll back after it is gone. Starting the new app after a quit and
closing it again: a window the user did not ask for.

## R8. Applying on macOS

**Decision.** At Restart time (or at quit), `ditto -x -k <zip> <dir>` extracts into a fresh folder **next to**
`Coris.app` (same volume, so renames are atomic), `Coris.app/Contents/Info.plist`'s
`CFBundleVersion` must equal the offered version, then the helper renames `Coris.app` to
`Coris.app.previous` and the new bundle into place. Rollback is the two renames reversed. The
signature (`package-macos.sh`, self-signed in releases, R15) is inside the bundle, so a whole-bundle swap keeps it valid; a
file fetched by curl has no quarantine flag, so no Gatekeeper question appears.

**App Management (macOS 13+).** The system may refuse, or ask the user before, an app modifying
another app bundle unless both share a Team ID; Coris has none (self-signed, R15). Not verified
yet, so the swap is preceded by a spike (`tasks.md` T014a) on macOS 13 or later: rename
`/Applications/Coris.app` from a copied helper of a self-signed build (and of an ad hoc one, to compare) and record what happens
(allowed, a system prompt, or `EPERM`). The code handles a refused rename either way: undo,
`ok: false, refused: true` with a reason that points to System Settings › Privacy & Security › App
Management, and the model treats that install as announce-only for the rest of the run without
marking the version failed, so the swap is tried again after the user allows it (spec US2).

**Spike result (T014a, macOS 27.2.1, 2026-12-16, `spike/results-*.txt`).** A helper copied to the
data folder and started by the app renamed `/Applications/CorisSpike.app` to `.previous` and the
next version into place, then started it, with no `EPERM` and no App Management prompt, for both
a self-signed and an ad hoc pair. The refused path stays as a fallback (other macOS versions, MDM);
its reason text is "macOS did not allow Coris to replace itself. Allow Coris in System Settings ›
Privacy & Security › App Management, then restart Coris." 

**Linux AppImage.** The file is copied into a `.coris-update-<pid>` staging folder next to the old
one (as the macOS bundle is, so one leftover rule covers both), set executable, and renamed over
the old file after the old one is renamed to `<name>.previous`. Same rollback.

## R9. The AppImage

**Decision.** `scripts/package-appimage.sh` builds an `AppDir` (`AppRun` = the binary, the existing
`dev.coris.Coris.desktop`, the icon from `assets/brand`) and runs `appimagetool` (a pinned release,
checked against a pinned SHA-256, run with `--appimage-extract-and-run` so the runner needs no FUSE).
`appimagetool` 1.9 downloads the latest static type 2 runtime unless one is given, so the script
also pins the runtime (`type2-runtime` release `20251108`, SHA-256 checked) and passes it with
`--runtime-file`. That runtime mounts with `fusermount3` or extracts itself and does not need
`libfuse2` on the user's machine (checked in T035 on a current Ubuntu without `libfuse2`).
No libraries are bundled: it needs the same system libraries as the tarball and the packages, as
the other Linux downloads do. x86_64 only (spec Assumptions).

## R10. The release pipeline

**Decision.** `release.yml` keeps the build matrix. The `release` job becomes four steps in order:
1. Checksums over every asset, then `minisign -S -s <key> -t "coris v$VERSION"` where the key
   comes from the secret `MINISIGN_SECRET_KEY` written to a temporary file; a missing secret fails
   the job.
2. Create a **draft** release with all files (the existing `softprops/action-gh-release` with
   `draft: true`).
3. A `verify` job downloads the draft's assets with `gh release download` and runs
   `scripts/verify-release.sh`: `minisign -V` against `assets/update/coris.pub`, the trusted
   comment, `sha256sum -c`, and the asset names of the contract.
4. A `publish` job runs `gh release edit --draft=false`. If `verify` fails, the release stays a
   draft and the run fails.

`GET /repos/.../releases` hides drafts from everyone who is not a collaborator, which is the
guarantee behind SC-005.

## R11. One model for the whole app

**Decision.** An `Entity<UpdateModel>` in a GPUI global (as `AppState` is), created at startup
with `UpdateModel::new(auto_check, ..)`: tests pass `false` or fake sources, so no test reaches the
network, and a source build (a debug build, or a path with `target` directly followed by `debug` or `release`) starts with it off. It
owns the 10 s / 6 h timer (`cx.background_executor().timer`), the single check and the single
download, and the `UpdateState` the views read. Each window's banner and the General page
observe it. "Check now" and the menu's "Check for Updates…" call the model; the General page's
own `UpdateCheck` is replaced by it. The window banner (`banner.rs`, warning only today) gains the
info variant and an action and a dismiss button, as `Notifications.dc.html` draws them; each
window's `banner()` asks the model after the settings and agents banners.
The release source and the downloader are fields holding closures, as `release_source` is today,
so window tests inject fakes.

## R12. Restart is the quit flow

**Decision.** `windows::restart_for_update` runs the quit flow with a restart flag: `quit_step`
(unsaved files per window), then `quit_after_files`. There, with the flag, nothing running skips
the dialog (the user already chose to restart, so `startup.confirm_quit` does not apply), and
something running opens `dialog::quit` (`crates/coris_ui/src/dialog.rs`) with a new parameter that
makes its title and button "Restart", puts "Coris will restart to install X." above the running
lines and hides "Don't ask again" (so a Restart never turns off the Quit question). The last
step writes `pending.json` with mode `restart`, starts the helper and calls `finish_quit`, which
already saves the open windows.

A plain Quit with an update ready and the switch On starts the helper with mode `quit` in both
places Coris quits: `finish_quit` and the early `cx.quit()` of `windows::quit` when no window is
open. Exits that do not go through `windows::quit` (logout, a crash, a kill) apply nothing; the
update stays ready. There is no "wait until idle": the design applies updates at the next start,
so a user who is busy quits later and gets the update then.

**Alternatives.** Waiting for the agents to go idle (the first draft): needs a definition of idle
across agents and terminals, a new state and a deferred unsaved-files dialog, for a case the
apply-at-quit rule already covers. A separate Restart dialog: a second copy of the running-work
wording that would drift from Quit's.

## R15. A stable app identity on macOS

**Decision.** `scripts/package-macos.sh` signs with the identity named by `CORIS_SIGN_IDENTITY`
when it is set and stays ad hoc (`--sign -`) otherwise, so local and fork builds keep working. The
release workflow imports a self-signed code signing certificate (`.p12`, from the secrets
`MACOS_SIGNING_P12`, base64, and `MACOS_SIGNING_PASSWORD`) into a temporary keychain, sets
`CORIS_SIGN_IDENTITY` to its SHA-1 hash, and after packaging checks with `codesign -d -r-` that the
designated requirement is `identifier "dev.coris.Coris" and certificate leaf = H"…"` (not a
`cdhash`). A missing secret fails the run, as the minisign key does. The temporary keychain is
deleted at the end of the job.

**Why.** TCC (the store of the user's privacy decisions) and App Management match an app by its
designated requirement. For an ad hoc signature that is the binary's hash, new in every build, so
every update would ask again; with a certificate it is the bundle id plus the certificate, the
same for every release. A self-signed certificate costs nothing and needs no Apple account. It does
not make the app trusted by Gatekeeper: the first install still needs "Open Anyway" (unchanged).

**Certificate.** Made once by the maintainer (`quickstart.md` §1): an RSA 2048 key, a certificate
with the extended key usage *code signing*, subject `Coris Code Signing`, valid 10 years, exported
as `.p12`. It is not added to any trust store. Whether `codesign` signs with an untrusted
certificate referenced by hash, and whether the permissions carry over between two versions signed
with it, was measured in the spike T014a.

**Spike result (T014a, macOS 27.2.1, 2026-12-16).** `codesign --sign <SHA-1>` signs with the
untrusted certificate, and both versions get the same designated requirement
`identifier "dev.coris.CorisSpike" and certificate leaf = H"…"`. After the swap the self-signed v2
read `~/Documents` without being asked again; the ad hoc pair (a different `cdhash` per build)
showed a dialog during the swap run and asked for `~/Documents` again. The certificate keeps the
permissions; ad hoc does not, as expected.

**Alternatives.** Developer ID with notarization: solves the first install too, but costs a paid
account; a later spec. Ad hoc: the permissions are asked again after every update.

## R13. Stable while running a pre-release

**Decision.** `newest` counts pre-releases on Stable while the running version has a pre-release
suffix. Every release so far is an alpha, so without this rule a default install would never be
offered anything; once a user runs a version without a suffix, Stable behaves as `014` says.

**Alternatives.** Default the channel to Preview: changes `014`'s default for everyone and keeps
pre-releases coming after 1.0.

## R14. One data folder, several installs

**Decision.** `ready.json` records `kind` and `target` of the install that downloaded it. The
model uses the ready folder only when they equal the running install's; otherwise it leaves it
alone. Leftovers of a cut-off swap are removed at start unless a helper is at work (data model,
Leftovers); every rule is a file and an age, no process lookup.
