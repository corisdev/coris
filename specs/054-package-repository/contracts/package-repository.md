# Contract: the Coris package repository

Base URL: `https://corisdev.github.io/coris/` (research R1). Channels: `stable`, `preview`.

## Source files

`/etc/apt/sources.list.d/coris.sources` (deb822; the package's template and the README write the same file):

```text
Types: deb
URIs: https://corisdev.github.io/coris/apt
Suites: @CHANNEL@
Components: main
Architectures: amd64
Signed-By: /usr/share/keyrings/coris-archive-keyring.asc
```

`/etc/yum.repos.d/coris.repo`:

```ini
[coris]
name=Coris (@CHANNEL@)
baseurl=https://corisdev.github.io/coris/rpm/@CHANNEL@
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-coris
```

`@CHANNEL@` is `preview` for a pre-release package, `stable` otherwise (`scripts/package-linux.sh`).

## Site paths

| Path | Content |
|---|---|
| `coris-archive-keyring.asc` | the public key(s), armored |
| `apt/dists/<channel>/InRelease` | clear-signed `Release` |
| `apt/dists/<channel>/Release`, `Release.gpg` | index of the suite (`Suite`, `Codename` = channel, `Components: main`, `Architectures: amd64`, `Acquire-By-Hash: yes`, `Date`; no `Valid-Until`) and its detached signature |
| `apt/dists/<channel>/main/binary-amd64/Packages[.gz]`, `by-hash/SHA256/<hash>` | the channel's packages |
| `apt/pool/main/c/coris/coris-<version>-linux-x86_64.deb` | the `.deb` of every kept version, under its release name |
| `rpm/<channel>/repodata/repomd.xml`, `repomd.xml.asc`, `*-primary.xml.gz` … | metadata (createrepo_c) and the detached armored signature of `repomd.xml` |
| `rpm/<channel>/coris-<version>-linux-x86_64.rpm` | the channel's signed `.rpm`, under its release name |
| `index.html` | what the site is, a link to the README's Linux section |

A version leaves the site when it is no longer among the 3 newest of a channel (data-model).

## README commands (FR-009)

```sh
# Debian, Ubuntu (preview shown; use stable once 0.1.0 is out)
curl -fsSL https://corisdev.github.io/coris/coris-archive-keyring.asc \
  | sudo tee /usr/share/keyrings/coris-archive-keyring.asc >/dev/null
printf 'Types: deb\nURIs: https://corisdev.github.io/coris/apt\nSuites: preview\nComponents: main\nArchitectures: amd64\nSigned-By: /usr/share/keyrings/coris-archive-keyring.asc\n' \
  | sudo tee /etc/apt/sources.list.d/coris.sources >/dev/null
sudo apt update && sudo apt install coris

# Fedora
sudo curl -fsSLo /etc/pki/rpm-gpg/RPM-GPG-KEY-coris https://corisdev.github.io/coris/coris-archive-keyring.asc
sudo curl -fsSLo /etc/yum.repos.d/coris.repo https://corisdev.github.io/coris/rpm/coris-preview.repo
sudo dnf install coris
```

(`rpm/coris-<channel>.repo` is also published on the site, with the content above.)

## Workflows

| Workflow / job | Uses `PACKAGE_SIGNING_KEY` | Does |
|---|---|---|
| `release.yml` › `build` (Linux) | yes | checks key vs `assets/linux/coris-archive-keyring.asc`; nfpm signs the `.rpm`; packages carry key and source template |
| `release.yml` › `publish` | no | after publishing, `gh workflow run package-repository.yml --ref main` (`actions: write`) |
| `package-repository.yml` (`workflow_dispatch`, `main`, one at a time) | yes | builds the site (R3, R5), signs, checks (R7), deploys to Pages, checks the live site |

## In the app (R9)

| Install | Updates hint for an announced version X |
|---|---|
| `SystemPackage` with `/etc/apt/sources.list.d/coris.sources` | `Coris X is available · sudo apt upgrade` |
| `SystemPackage` with `/etc/yum.repos.d/coris.repo` | `Coris X is available · sudo dnf upgrade` |
| any other | `Coris X is available` (as today) |

The banner is unchanged: "Coris X is available · Release notes · ×". Nothing is run.
