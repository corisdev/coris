# Data model: apt and dnf repository for the Linux packages

## Eligible release (R3)

| Field | Source | Rule |
|---|---|---|
| tag, version | GitHub release | published (not a draft); version is the tag without `v` |
| channel | version | pre-release (`-` suffix) → Preview only; final → Stable and Preview |
| `.deb`, `.rpm` | release assets `coris-V-linux-x86_64.{deb,rpm}` | both present; each matches its line of `SHA256SUMS.txt`, whose minisign signature checks with `assets/update/coris.pub` |
| signed | `.rpm` header | signed by a key of `assets/linux/coris-archive-keyring.asc`; unsigned → not eligible |

Selection: Stable = the 3 newest eligible finals; Preview = the 3 newest eligible releases. Order is semver (`0.1.0-alpha.9` < `0.1.0`).

## Repository site (R5)

The whole Pages site, built fresh each run from the selection: the public key, per channel the apt index (signed `InRelease`/`Release.gpg`, `Packages`, by-hash copies) and the rpm metadata (`repodata/`, `repomd.xml.asc`), the package files, `index.html`. Size ≤ 500 MB.

## Signing key (R4, R8)

| Part | Where |
|---|---|
| private key (armored, no passphrase) | secret `PACKAGE_SIGNING_KEY`, only in the Linux build job (rpm signing) and the repository job |
| public key(s) | `assets/linux/coris-archive-keyring.asc` (`UNSET` until created); site root; in the packages (R6) |
| fingerprint | README and `CONTRIBUTING.md` |

Validation: a job using the secret fails when it is empty, when the committed file is `UNSET`, or when the secret's fingerprint is not in the committed file.

## Package source on a system (R6)

States, per system:

```text
none ──first install/upgrade of a 054+ package──▶ added (source file + marker)
added ──user edits or deletes source──▶ user-owned (marker stays; upgrades never touch it)
added | user-owned ──apt purge / dnf remove──▶ none (source and marker deleted)
added | user-owned ──apt remove──▶ unchanged (as a conffile would)
README source present ──package install──▶ user-owned (file kept, marker created)
```

| Item | deb | rpm |
|---|---|---|
| template (package file) | `/usr/share/coris/coris.sources` | `/usr/share/coris/coris.repo` |
| source (added once) | `/etc/apt/sources.list.d/coris.sources` | `/etc/yum.repos.d/coris.repo` |
| key (package file) | `/usr/share/keyrings/coris-archive-keyring.asc` | `/etc/pki/rpm-gpg/RPM-GPG-KEY-coris` |
| marker | `/var/lib/coris/repository-added` | same |

## Update command of an install (R9, `coris_workspace`)

`UpdateCommand { Apt, Dnf }`, found from the probe: `Apt` when `/etc/apt/sources.list.d/coris.sources` exists, else `Dnf` when `/etc/yum.repos.d/coris.repo` exists, else none. Only meaningful for `InstallKind::Announce(AnnounceReason::SystemPackage)`; any other kind has none.

| Command | Text |
|---|---|
| `Apt` | `sudo apt upgrade` |
| `Dnf` | `sudo dnf upgrade` |
