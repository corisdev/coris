# Data model: Automatic updates (045)

Core types live in `coris_workspace::updates`; none exposes `minisign-verify` or curl.

## InstallKind (`install.rs`)

| Field | Values | Self-updates |
|---|---|---|
| `InstallKind.MacApp { bundle }` | the `.app` the process runs from, folder writable | yes |
| `InstallKind.AppImage { path }` | the file named by `APPIMAGE`, folder writable | yes |
| `InstallKind.Announce(reason)` | `reason` is one of `PackageManaged`, `SystemPackage`, `Other` (tarball, read-only, translocated) | no |

A build from source is `Announce(Other)` and also makes no automatic check. It is a debug build, or an executable whose path has a `target` component directly followed by `debug` or `release`.

`InstallKind::target()` is the path a swap would replace (`bundle` or `path`); it identifies the install that owns a ready update.

A `MacApp` whose swap macOS refused (spec US2, App Management) is treated as `Announce(Other)` for the rest of that run; the model holds that, not the probe. The ready folder is kept and the version is not marked failed, so the next start tries again.

## Offer (`offer.rs`)

| Field | Notes |
|---|---|
| `Offer.version` | semver, without `v` |
| `Offer.page_url` | the release page, for "Release notes" and announce-only |
| `Offer.asset: Option<AssetRef>` | the platform's asset; `None` makes the offer announce-only |
| `Offer.sums`, `Offer.signature: Option<AssetRef>` | `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig` |

`AssetRef { name, url, size }`. An offer is installable when the install kind self-updates and the
asset, the sums and the signature are all present.

Selection (`updates::newest`): drafts skipped; on Preview every release counts; on Stable a
pre-release counts only while the running version is itself a pre-release; the newest version
above the running one wins.

## UpdateState (`offer.rs`)

```text
Idle ──check──▶ Checking ──none newer──▶ Idle (manual: "up to date" shown)
                   │ newer, announce-only ───────────────▶ Available(offer) (Release notes)
                   │ newer, installable, switch On ──────▶ Downloading{offer, received, total}
                   │ newer, installable, switch Off ─────▶ Available(offer) (Download)
                   │ failed to check ────────────────────▶ Idle (manual: the reason shown)
Available(installable) ──Download──▶ Downloading
                                              │ verified ──────────────────▶ Ready(offer)
                                              │ cut off / hash mismatch ───▶ Failed{version, reason, retry: true}
                                              │ signature / comment / line ▶ Failed{version, reason, retry: false}
Failed ──next interval──▶ Checking (a retry: false version is not offered again)
Ready ──Restart to update (quit flow confirmed)──▶ [helper, mode restart]
Ready ──quit, switch On──▶ [helper, mode quit]
Ready ──quit, switch Off──▶ (kept; verified again at next start)
Available | Ready ──×──▶ same state, banner hidden (dismissed 24 h)
Available | Ready ──Skip this version──▶ Idle (skipped; the ready folder, if any, is deleted)
```

Rules: Checking and Downloading never overlap (one of each in the app). A version in
`UpdateRecord.failed` or `skipped` is not offered by an automatic check; `dismissed` only hides the
banner until its time. `Check now` ignores *dismissed* and *skipped* and always shows its result,
but never offers a *failed* version.

`Failed.retry: true` (download cut off, hash mismatch, disk full, data folder not writable) only
deletes the files and shows in the Updates row's hint, never in the banner; `retry: false` (bad
signature, wrong signed comment, asset not listed, rollback by the helper) also sets
`UpdateRecord.failed` and shows the failure banner. A swap refused by the system is neither: the
ready folder is kept, nothing is recorded, and the running install is announce-only until the next
start.

## UpdateRecord (`offer.rs`, stored in `update_state`)

| Field | Meaning |
|---|---|
| `UpdateRecord.skipped: Option<String>` | version hidden until a newer one ships |
| `UpdateRecord.dismissed: Option<(String, i64)>` | version and Unix ms until which its banner is hidden (24 h) |
| `UpdateRecord.failed: Option<String>` | version that failed verification or did not start |
| `UpdateRecord.last_checked: Option<i64>` | Unix ms of the last check that reached GitHub, for "checked 2 hours ago" |

`for_new_version(v)` forgets `skipped`/`dismissed` for versions other than `v`. Serialized as JSON
in `update_state.json`; unknown fields are ignored, a bad row reads as empty.

## Folders under `<data>/update/`

`download/<asset>.part` while downloading (the *part file*), with the list and its signature beside it; `ready/` once verified (the *ready folder*);
`helper`, `pending.json`, `swap.lock`, `update-result.json` around a swap
(`contracts/update-helper.md`). The *swap staging* folder is made next to the app, never here.

## Ready folder (`<data>/update/ready/`)

`<asset>` (verified file), `SHA256SUMS.txt`, `SHA256SUMS.txt.minisig`, `ready.json`
`{ "version", "asset", "sha256", "kind", "target" }`. `kind` and `target` name the install that
downloaded it (`InstallKind::target()`): any other install ignores the folder and never deletes it.
Re-verified in full (signature, signed comment, hash) at every start by its own install; any
mismatch deletes the folder. Only one version is kept: a newer verified one replaces it. A ready
version the current channel would not offer (Preview switched to Stable) is deleted.

## Leftovers (FR-013)

At start, before the model checks anything. A helper is at work while `pending.json` exists and is
younger than 30 seconds (it deletes the file as it exits, at most about 11 seconds after it was
written); then nothing is touched. Otherwise `pending.json`, `swap.lock`, `helper`, `<target>.previous`,
`<target>.failed` and `.coris-update-*` staging folders next to the target are removed; a target that was renamed to
`<target>.previous` and never replaced is renamed back first. A
`swap.lock` older than 30 seconds is stale and is not waited for. Ages come from the file's
modified time, so no process needs to be looked up.

## Pending swap and result (`contracts/update-helper.md`)

`pending.json` (what the helper must do, including `mode`: `restart` or `quit`) and
`update-result.json` (what it did, read once by the next start to set `failed` and show
"Update to X failed").

## Setting

`updates.auto_check: bool`, default `true`, user scope only (`coris_settings::UpdateSettings`).
Its label is "Install updates automatically"; it gates the automatic check, the download and the
apply at quit.
