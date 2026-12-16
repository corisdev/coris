# Quickstart: Linux .deb and .rpm packages (046)

## 1. Build and check locally (Linux x86_64 with Docker, or a Linux VM)

```sh
cargo build --release --locked --target x86_64-unknown-linux-gnu -p coris
scripts/package-linux.sh x86_64-unknown-linux-gnu 0.1.0-alpha.8 dist
scripts/check-linux-packages.sh 0.1.0-alpha.8 dist
```

Expected: `dist/coris-0.1.0-alpha.8-linux-x86_64.deb` and `.rpm`; the check prints one OK line
per image (Ubuntu 24.04, Debian 13, Fedora 43). On a machine newer than Ubuntu 24.04,
`package-linux.sh` refuses the binary (glibc above 2.39), which is the FR-012 check working; build
in an `ubuntu:24.04` container or rely on CI.

## 2. The check fails when it should

- Link a library that is not declared (or remove one from `declared` in
  `scripts/package-linux.sh`): `package-linux.sh` fails naming the soname.
- Remove `libxkbcommon-x11-0` from the deb `depends`: `check-linux-packages.sh` fails on Ubuntu at
  `version` (the loader cannot find `libxkbcommon-x11.so.0`). Removing `libxkbcommon0` does not
  fail, because `libxkbcommon-x11-0` pulls it in.

## 3. Release

Push a test tag (`v0.1.0-alpha.8`). Expected: the build job runs on `ubuntu-24.04`; the draft has
the `.deb` and `.rpm`; `SHA256SUMS.txt` lists them; verify and publish pass.

## 4. On a real desktop

1. Ubuntu 24.04 desktop: `sudo apt install ./coris-V-linux-x86_64.deb`. Coris is in the app grid
   with its icon, opens, and its window groups under that icon in the dock. `coris ~/src/x` opens
   the folder.
2. Settings › General: the Updates hint shows the running version; "Check now" against a newer
   release shows "Coris X is available · Release notes · ×" and downloads nothing.
3. Install the newer `.deb` over it: upgraded, entry and icon still there.
4. `sudo apt remove coris`: entry, icon and `/usr/bin/coris` gone; `~/.config` and the data folder
   untouched.
5. Fedora 43 Workstation: the same with `dnf`.
6. The AppImage of the same release starts on Ubuntu 24.04 (it did not before: glibc 2.43).

Record the result in `spec.md` Status.
