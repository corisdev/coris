# Data model: Linux .deb and .rpm packages (046)

No runtime data. The only model is the package definition (`assets/linux/nfpm.yaml`).

## Package

| Field | Value | Rule |
|---|---|---|
| name | `coris` | same in both formats (FR-005) |
| version | `V` from the tag, `version_schema: semver` | pre-release → `~` (research R4, FR-004) |
| release (rpm) | `1` | |
| arch | `amd64` (deb) / `x86_64` (rpm) | x86_64 only |
| maintainer | `Coris <https://github.com/shoaldev/coris>` | no personal address |
| homepage | `https://github.com/shoaldev/coris` | |
| license | `Apache-2.0` | |
| section / group | `devel` / `Development/Tools` | |
| description | "Run and supervise AI coding agents, with the editor, file and git tools needed to review their work." | |

## Files

| Source | Destination | Mode |
|---|---|---|
| `target/<triple>/release/coris` | `/usr/bin/coris` | 0755 |
| `assets/linux/dev.shoal.Coris.desktop` | `/usr/share/applications/dev.shoal.Coris.desktop` | 0644 |
| `assets/brand/coris-app-icon.svg` | `/usr/share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg` | 0644 |
| `LICENSE` | `/usr/share/doc/coris/copyright` (deb), `/usr/share/licenses/coris/LICENSE` (rpm, `%license`) | 0644 |

Nothing else; no `managed-by-package-manager` marker (spec Clarifications).

## Dependencies

As research R2's table: required = linked libraries and the dlopened Vulkan loader and Wayland
client; recommended = EGL fallback, Vulkan driver, `xdg-desktop-portal`.

## Validation

- Every `NEEDED` soname of the binary is in the declared linked list; otherwise packaging fails.
- The highest `GLIBC_x.y` the binary asks for is ≤ `2.39`; otherwise packaging fails.
