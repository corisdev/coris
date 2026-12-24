# Coris Constitution

Coris is a Rust-native agent development environment (ADE): a desktop app for
running and supervising AI coding agents, with the editor, file and git tools
a person needs to review their work. Architecture is described in
`docs/ARCHITECTURE.md`; this document holds the rules every change must keep.

## Core Principles

### I. Core crates do not depend on GPUI

Logic lives in core crates (`coris_settings`, `coris_workspace`, `coris_project`,
`coris_lsp`, `coris_git`, `coris_terminal`, `coris_agent`) that MUST NOT depend on
`gpui-kit` or any GPUI crate. Only `coris_ui` and the `coris` binary may. Views
are thin: they render state owned by a core crate and forward user actions to
it. This keeps logic testable in CI without a window or GPU.

### II. Core logic is tested

Every behavior added to a core crate MUST come with a unit or integration test
in the same change. UI code is covered by GPUI window tests where the behavior
is interactive (focus, input, selection); visual layout is checked by running
the app.

### III. Repository code is untrusted until the user says otherwise

Opening a folder MUST NOT execute anything from it. Language servers are off
each time a folder is opened and start only after the user turns them on for
it; no setting turns them on. Agents act through explicit permission
decisions; Coris never auto-approves a tool call the user has not allowed.

### IV. Coris holds no credentials

Coris MUST NOT store, log or transmit API keys or tokens. Authentication belongs
to each agent's own CLI and to the user's git credential helper and SSH agent.

One exception, for MCP servers only: a secret an MCP server needs (a value the
user types for a reference in a server's settings, or an OAuth token for an
MCP server) MAY be stored, and only in the operating system's keychain (macOS
Keychain, the Secret Service on Linux). Settings files hold only a reference to
it. It MUST NOT be written to a settings file or the SQLite state, logged, shown
on screen, or sent anywhere but to the server it belongs to. If no keychain is
available, Coris asks each time and keeps nothing. Agents, git and every other
service stay outside this exception.

### V. External protocols stay behind our own types

ACP, LSP and git library types MUST NOT appear in the public API of a core
crate beyond the crate that wraps them. These protocols and libraries change;
the wrapper absorbs the change.

### VI. Simplicity

Add a crate, trait or abstraction only when a second concrete use exists. Add
a dependency only when it is used in the same change, and pin it through
`[workspace.dependencies]`.

## Quality Gates

A change is mergeable when all of these pass on the pinned toolchain
(`rust-toolchain.toml`):

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`

`unsafe` is forbidden workspace-wide. Supported platforms are macOS and Linux;
code MUST NOT make Windows support harder without reason (use `std::path`,
avoid hard-coded separators and shells).

## Development Workflow

Each milestone in `docs/ARCHITECTURE.md` is one Spec Kit feature under
`specs/<nnn>-<name>/`, developed on its own branch: specify, plan, tasks,
implement. Small milestones may skip the optional clarify and analyze steps.
Specs describe behavior and refer to `docs/ARCHITECTURE.md` for structure
instead of repeating it; when a feature changes the architecture, that
document is updated in the same change.

## Governance

This constitution overrides other project guidance where they conflict.
Amending it requires a change that states the reason and updates any spec or
document the amendment contradicts. A plan that violates a principle MUST name
the violation and justify it in its Complexity Tracking section.

**Version**: 1.2.0 | **Ratified**: 2026-12-11 | **Last Amended**: 2026-12-24

1.2.0: a folder's language server switch is no longer kept in settings, so code
of a repository runs only when the user asks for it in that sitting (III).
