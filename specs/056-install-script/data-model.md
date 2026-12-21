# Data model: Install script and Linux self-update from the tarball

## Install kind (`coris_workspace::updates::InstallKind`)

| Variant | When (`classify`, in order) | Target replaced | `name()` | Asset |
|---|---|---|---|---|
| `Announce(Other)` | a source build (`045`) | none | none | none |
| `Announce(PackageManaged)` | `managed-by-package-manager` beside the executable | none | none | none |
| `LinuxApp { folder }` | Linux, executable is `<folder>/bin/coris`, `folder` named `coris.app`, parent of `folder` writable | `folder` | `linux-app` | `coris-<v>-linux-<arch>.tar.gz` |
| `MacApp { bundle }` | macOS, unchanged (`045`) | `bundle` | `mac-app` | `coris-<v>-macos-<arch>.zip` |
| `Announce(Other)` | everything else (a `/usr` binary, a flat folder, read-only, translocated) | none | none | none |

Removed: `AppImage { path }`, `AnnounceReason::SystemPackage`,
`InstallProbe::appimage`, `UpdateCommand`.

`InstallProbe { exe, os, debug_build }`: `exe` is the canonical path of the
running executable (links resolved).

A `ready.json` whose `kind` is `appimage` (kept by an earlier version) does
not belong to any install and is deleted at start, as any foreign one is
(`045` data-model, Ready folder).

## Staging a `LinuxApp` update

```text
<parent>/.coris-update-<pid>/          staging (STAGING_PREFIX, existing)
└── coris.app/                          the tarball's only top folder
    └── bin/coris                       executable; `--version` = "coris <v>"
<parent>/coris.app                      target (renamed to coris.app.previous during the swap)
```

Validation before `pending.json` is written: exactly one top entry, a folder
named `coris.app`; `bin/coris` is a file with an executable bit; its
`--version` output is `coris <offered version>`. Any failure removes the
staging folder and returns `ApplyError` (as for `MacApp`).

State transitions are those of `045` (`Available → Downloading → Ready →`
helper swap → next start reads `update-result.json`), unchanged.

## Install script state (on the user's machine)

| Path | Linux | macOS |
|---|---|---|
| program folder | `~/.local/coris.app` | `/Applications/Coris.app` |
| command link | `~/.local/bin/coris` → `~/.local/coris.app/bin/coris` | `~/.local/bin/coris` → `/Applications/Coris.app/Contents/MacOS/coris` |
| launcher entry | `~/.local/share/applications/dev.coris.Coris.desktop` | (none; the `.app`) |
| temporary | `~/.local/.coris-install-XXXXXX`, removed on exit | `$TMPDIR/coris-install-XXXXXX`, removed on exit |
| during replace | `~/.local/coris.app.previous`, removed after | `/Applications/Coris.app.previous`, removed after |

Inputs: `CORIS_CHANNEL` (`stable` default, `preview`), `CORIS_BUNDLE`
(a local tarball or zip; `SHA256SUMS.txt` beside it).
