# UI contract: Settings screen

## Actions and keys

| Action | Key | Effect |
|---|---|---|
| `settings_view::OpenSettings` | `cmd-,` on macOS, `ctrl-,` elsewhere; no key context | Selects `CenterTab::Settings` (opens its tab when closed) and hides the right sidebar while active. |

The title bar's gear button (`title-settings`) dispatches `OpenSettings`. `008-command-palette` adds "Open settings" to the palette.

## Element ids

| Id | Where |
|---|---|
| `title-settings` | Gear button in the title bar (today an icon without id; becomes a button) |
| `center-tab-Settings` | The Settings tab in the center tab bar (ids follow `center-tab-Rebase`); close button `center-tab-Settings-close` |
| `settings-view` | The Settings body (navigation + content) |
| `settings-nav` | Navigation column, `SETTINGS_NAV_WIDTH` (180) on `PANEL`, `BORDER` divider on its right |
| `settings-nav-general`, `settings-nav-agents`, `settings-nav-permissions`, `settings-nav-appearance`, `settings-nav-keymap` | Navigation rows, 30 high; aria label is the entry name, plus " (current)" on the current one |
| `settings-content` | Content area, padding 20 × 28, sections 22 apart |
| `settings-agents` | The Agents section: heading, description line, table |
| `settings-agent-<id>` | One agent row, `AGENT_ROW_HEIGHT` (44) |
| `settings-agent-<id>-chat` | Its chat command cell, redacted ("—" when none); tooltip and aria label hold the full redacted command |
| `settings-agent-<id>-state` | "Found" (`SUCCESS`) or "Not found" (`MUTED`) |
| `settings-agent-<id>-edit` | Edit button, no handler (FR-005) |
| `settings-add-agent` | "+ Add agent" button, no handler (FR-005) |
| `settings-placeholder` | A page not built yet: its heading and "Not available yet" in `MUTED` |
| `status-settings` | "Settings" on the left of the status bar, while Settings is active |
| `status-saved` | "Saved to <file>" on the right, once a settings file was written this session |

## Text

- Agents description: "The chat command starts the agent's ACP adapter. The CLI command runs it in a terminal."
- Section heading: 16, weight 600, `FOREGROUND_BRIGHT`; description `MUTED`.
- Current navigation row: `SELECTED` background, `FOREGROUND_BRIGHT` text; others `MUTED`.

## Shell

- `Shell.settings_section: SettingsSection` (default `Agents`).
- `Shell::open_settings(&mut self, cx)` — selects the tab; used by the action and the button.
- `Shell::select_settings_section(&mut self, section, cx)`.
