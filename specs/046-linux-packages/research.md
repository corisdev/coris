# Research: Linux .deb and .rpm packages (046)

## R1. The packaging tool

**Decision.** nfpm `v2.49.2` (`goreleaser/nfpm`), the `nfpm_2.49.2_Linux_x86_64.tar.gz` release
asset, checked against SHA-256 `494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15`
(from the release's `checksums.txt`), downloaded by `scripts/package-linux.sh` exactly as
`scripts/package-appimage.sh` downloads `appimagetool`. One file, `assets/linux/nfpm.yaml`,
describes both packages; the script runs `nfpm package --packager deb` and `--packager rpm` with
`--target` set to the release names.

**Why.** One definition for both formats (FR-001), a single static Go binary (no Rust dependency,
no `cargo install` in CI, FR-011), version and arch from the environment (`${CORIS_VERSION}`), and
soname-style requirements for rpm (R2). It reads the files from the repository, so the package
metadata does not live in `crates/coris/Cargo.toml`.

**Alternatives.**
- `cargo-deb` + `cargo-generate-rpm` (branch `ci/linux-packages`, `5502d2f`): two tools, two
  metadata blocks in `Cargo.toml` that must be kept the same, `cargo install` or
  `taiki-e/install-action` in CI, and `$auto` deps that run `dpkg-shlibdeps` (needs the build
  machine's dpkg database; adds nothing for the dlopened libraries).
- Tauri bundler (Athas): needs a Tauri project only to package a prebuilt binary.
- `dpkg-deb` + `rpmbuild` by hand: two formats to write and keep in step.

## R2. What the binary needs at run time

Read from the `v0.1.0-alpha.7` Linux binary (`llvm-readelf -d`, `strings`):

| Kind | Library | Debian/Ubuntu package | Fedora (rpm requirement) |
|---|---|---|---|
| linked (`NEEDED`) | `libc.so.6`, `libm.so.6`, `ld-linux-x86-64.so.2` | `libc6 (>= 2.39)` | `libc.so.6(GLIBC_2.39)(64bit)` |
| linked | `libgcc_s.so.1` | `libgcc-s1` | `libgcc_s.so.1()(64bit)` |
| linked | `libz.so.1` | `zlib1g` | `libz.so.1()(64bit)` |
| linked | `libxcb.so.1` | `libxcb1` | `libxcb.so.1()(64bit)` |
| linked | `libxkbcommon.so.0` | `libxkbcommon0` | `libxkbcommon.so.0()(64bit)` |
| linked | `libxkbcommon-x11.so.0` | `libxkbcommon-x11-0` | `libxkbcommon-x11.so.0()(64bit)` |
| opened (`dlopen`) | `libvulkan.so.1` (the renderer) | `libvulkan1` | `libvulkan.so.1()(64bit)` |
| opened | `libwayland-client.so.0` (Wayland sessions) | `libwayland-client0` | `libwayland-client.so.0()(64bit)` |
| opened, fallback | `libEGL.so.1`, `libwayland-egl.so.1` | recommends `libegl1`, `libwayland-egl1` | recommends `libglvnd-egl`, `libwayland-egl` |

Recommended, not required: `xdg-desktop-portal` (file dialogs, open-with), and a Vulkan driver
(`mesa-vulkan-drivers | vulkan-icd` on Debian; `mesa-vulkan-drivers` on Fedora), which desktop
installs already have.

The input's fontconfig, OpenSSL and ALSA are **not** needed: nothing links or opens them.

**Decision.** Declare the table above in `assets/linux/nfpm.yaml`. rpm uses soname requirements
(`libxcb.so.1()(64bit)`), which dnf resolves to whatever package provides them on each Fedora
release; deb uses package names, which are stable for these libraries across Ubuntu 24.04+ and
Debian 13 (none was renamed by the 64-bit `time_t` transition).

**Check (FR-003).** `scripts/package-linux.sh`, before packaging, reads the binary's `NEEDED`
entries (`readelf -d`) and fails when one is not in a fixed list of the linked sonames above; it
reads the highest `GLIBC_x.y` the binary asks for (`objdump -T`) and fails when it is above
`2.39` (FR-012). A new linked library thus fails the release until it is declared. Libraries opened
with `dlopen` cannot be read from the ELF headers; their list stays by hand (the table above) and
is covered by the install check (R5) only as far as `coris --version` goes.

## R3. Build base and glibc

`ubuntu-latest` is Ubuntu 26.04 (runner image `ubuntu26/20261129.15`, the `v0.1.0-alpha.7` build
log), glibc 2.43; the binary uses `acosf@GLIBC_2.43` and others, so it does not start on Ubuntu
24.04 or Debian 13.

**Decision.** `runs-on: ubuntu-24.04` for the Linux row of the `build` matrix in `release.yml` and
of `cache-release.yml` (the cache is keyed by target only, so a cache from 26.04 would bring C
objects compiled against glibc 2.43 headers). glibc 2.39 gives Ubuntu 24.04+, Debian 13 (2.41),
Fedora 40+ (2.39). `ci.yml` stays on `ubuntu-latest` (tests, not shipped binaries).

**Alternatives.** A `debian:bookworm` container (glibc 2.36) adds Debian 12, but the build then has
to install Rust, the `-dev` libraries and the cache inside the container; not worth it for one more
distribution now (user decision, 2026-12-16).

## R4. Versions

nfpm with `version_schema: semver` splits `0.1.0-alpha.7` into version `0.1.0` and prerelease
`alpha.7` and writes `0.1.0~alpha.7` for both deb and rpm, so `0.1.0~alpha.7 < 0.1.0~alpha.8 <
0.1.0` in `dpkg --compare-versions` and `rpmdev-vercmp` (FR-004). `release: 1` for rpm. The
install check (R5) asserts the ordering on the built files' versions, so a change in nfpm's
behavior fails CI.

## R5. Install check in CI

**Decision.** In the Linux build job, after packaging, run each package in a clean container with
the runner's Docker:

- `ubuntu:24.04` and `debian:trixie`: `apt-get update && apt-get install -y ./coris-V-linux-x86_64.deb`,
  then `coris --version` equals `V`, the files of FR-002 exist, `apt-get remove -y coris` leaves none
  of them.
- `fedora:43` (the oldest Fedora supported in December 2026): `dnf install -y ./coris-V-linux-x86_64.rpm`,
  the same checks, `dnf remove -y coris`.
- In the Debian container, `dpkg --compare-versions` of the built version against `V` without its
  suffix (R4).

The loader resolves every `NEEDED` library at `exec`, so `--version` fails when a linked library is
missing; `dlopen`ed ones are not exercised (R2). One script, `scripts/check-linux-packages.sh`,
runs the checks so the maintainer can run it locally with Docker.

## R6. Launcher entry and icon caches

Both formats: on install and remove, run `update-desktop-database -q /usr/share/applications` and
`gtk-update-icon-cache -q -t /usr/share/icons/hicolor` when present (`|| true`). Fedora's
filetriggers and Debian's triggers already do this on most systems; the scripts cover the rest
(Edge Cases). The scripts are two lines in `assets/linux/postinst.sh` used for `postinstall` and
`postremove` of both formats.

## R7. Asset names

`coris-V-linux-x86_64.deb` and `coris-V-linux-x86_64.rpm`, as the spec says, like every other
asset. `045`'s `contracts/release-assets.md` listed `coris_V_linux_x86_64.deb` ahead of time; that
row is corrected in the same change. The updater never fetches either (it picks the AppImage by its
exact name), so the names are only for people.
