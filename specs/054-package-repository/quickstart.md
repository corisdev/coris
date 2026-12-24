# Quickstart: apt and dnf repository for the Linux packages

## Maintainer setup (once)

1. Create the key (no passphrase, RSA 4096, no expiry) on a trusted machine, as `CONTRIBUTING.md` will describe (research R4):
   `gpg --batch --passphrase '' --quick-gen-key 'Coris Packages' rsa4096 sign never`
2. Commit the public key as `assets/linux/coris-archive-keyring.asc` (`gpg --armor --export <fingerprint>`), replacing `UNSET`.
3. Store the private key as the repository secret `PACKAGE_SIGNING_KEY` (`gpg --armor --export-secret-keys <fingerprint>`), then delete it from the machine or keep it offline.
4. Turn on Pages with the source "GitHub Actions" (Settings › Pages, or `gh api -X POST repos/shoaldev/coris/pages -f build_type=workflow`).

## Checks

1. **Without the secret** — run the release workflow on a test tag with `PACKAGE_SIGNING_KEY` unset: the Linux build fails at the key check; no release is created (FR-004).
2. **Packages** — `scripts/check-linux-packages.sh V dist` (Docker): each image installs the package, finds the key and `/etc/apt/sources.list.d/coris.sources` or `/etc/yum.repos.d/coris.repo` naming `preview` for a pre-release; `apt remove` keeps the source, `apt purge` / `dnf remove` delete it and the marker; deleting the source and reinstalling does not bring it back (R7, FR-014).
3. **Site, before deploy** — `scripts/build-package-repository.sh site` then `scripts/check-package-repository.sh site`: Ubuntu 24.04 and Fedora 43 containers install `coris` from the built site with signature checks on; `coris --version` is the channel's newest version (FR-005).
4. **Tampering** — change one byte of `site/apt/dists/preview/InRelease` or `site/rpm/preview/repodata/repomd.xml` and rerun step 3: apt and dnf refuse the source (User Story 1 s5).
5. **Release flow** — push a test pre-release tag: after `publish`, `package-repository.yml` runs on `main`, deploys, and its live check passes. Within 30 minutes (SC-002):
   - on a clean Ubuntu 24.04 with the **previous** `.deb` of this feature installed from the file: `sudo apt update && sudo apt upgrade` installs the new version (User Story 1 s1).
   - on Fedora: `sudo dnf upgrade` installs it (User Story 2).
6. **Channels** — a pre-release is listed in `preview` only; after a final release both list it (User Story 3).
7. **Retention** — after a fourth eligible release, the oldest leaves the channel; the site stays under 500 MB (FR-006, SC-004).
8. **Re-run** — run `package-repository.yml` by hand twice: same site content (User Story 4 s4).
9. **App** — `cargo test -p coris_workspace updates::install` and `cargo test -p coris_ui update_model`: the hint names `sudo apt upgrade` only with the apt source present (R9).
