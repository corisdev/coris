# Implementation Plan: Alert dialogs, toast and banner

**Branch**: `feat/013-dialogs` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/013-dialogs/spec.md`, clarified on 2026-12-17 (toast
timing and places, where "Don't ask again" is kept, one dialog at a time).

**Design reference**: `corisdev/coris-design` @ `adafc19` (`Dialogs.dc.html`,
`Notifications.dc.html`).

## Summary

Most of the dialog frame exists: other specs built the levels and variants they needed in
`dialog.rs` and the window banner in `banner.rs` (research R1). This feature finishes the frame
and makes it the only look for messages. It adds the confirm and permission levels with one icon
shape per level (R3); puts the default button, Enter, Escape and the focus ring in the frame
instead of in each dialog (R4); makes "Don't ask again" a piece of the frame and moves Quit with
nothing running to the confirm level (R5); adds the typed confirmation (R6); and restyles the
permission dialog to the design, with Enter ignored for its first 500 ms (R8). Messages move from the component library's notification to
our own toast: a plain queue with the design's limit of 3, "+N more", a 5 s that runs only while
a toast is shown, not hovered and not under a dialog (R9), and all 52 call sites move to it
(R10). Banners gain the region and panel places (R11). Permission requests that arrive while a
dialog is open wait and open in turn (R12). No core crate changes: Part B's situations belong to
their own specs.

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `gpui-kit` 0.13 (`gpui-component` 0.13.0): `Dialog`
through `window.open_dialog` with `on_ok`, `on_cancel`, `on_close`; the root's focus scope and
focus restore; `Input` for the typed confirmation; `deferred(..).with_priority(..)` for the toast
layer. The library's `notification` module stops being used by `coris_ui`.

**Storage**: none. `startup.confirm_quit` (`036`) is written as today.

**Testing**: unit tests for the toast queue (plain Rust, supplied times); `coris_ui` window tests
for dialogs (Enter, Escape, Tab, focus return, typed confirmation), toasts (test executor clock,
hover, limit) and the permission queue; the `shot` example for sizes against the design (R13,
R14).

**Target Platform**: macOS and Linux; no platform code; nothing that makes Windows harder.

**Project Type**: desktop application in a Cargo workspace; touches `coris_ui` only, plus
`docs/ARCHITECTURE.md`.

**Performance Goals**: none beyond what is there. The toast clock ticks every 100 ms only while a
timed toast is shown and stops otherwise; an idle window schedules nothing.

**Constraints**: FR-006 (no "Don't ask again" on destructive); FR-008c (one dialog);
constitution III (a permission decision goes back to its session only; no approval the user did
not give: FR-011a, R8); constitution IV (error details are shown as received; Coris adds nothing).

**Scale/Scope**: one new module (`toast.rs`, about 400 lines with tests); `dialog.rs` frame and
six dialogs reworked; `banner.rs` about +80 lines; 52 message call sites in 23 files moved by a
mechanical rule; `theme.rs`, `sample.rs`, `visual.rs`, `lib.rs`, `agent_sessions.rs`,
`windows.rs` edited.

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: no core crate is touched. The toast queue is view state with no domain meaning; it is plain Rust inside `coris_ui` and tested without a window. |
| II. Core logic is tested | Pass: no core behavior is added. Interactive UI gets window tests (R14); the queue gets unit tests. |
| III. Repository code is untrusted | Pass: the permission dialog's decision goes to its session only (FR-011), and a workspace layer cannot turn a question off (R5). The design makes "Allow once" the default of a dialog that opens by itself, so the dialog ignores Enter for its first 500 ms (FR-011a, R8). |
| IV. No credentials | Pass: nothing stored or sent; details show git's output unchanged. |
| V. Protocol types stay inside | Pass: `AgentPermission` takes strings and callbacks, as today. |
| VI. Simplicity | One entry in Complexity Tracking (region and panel banners before their first real state). Otherwise pass: no crate, trait or dependency; no general dialog queue, only the permission one (R12); `Info` and `Confirm` structs replace hand-built dialogs that exist. |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/013-dialogs/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R14
├── data-model.md
├── quickstart.md
├── contracts/
│   └── ui.md            # dialog functions, defaults, ids; toast and banner API; shot modes
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_ui/src/
├── dialog.rs            # Level + Confirm, Permission; frame(default, footer_left); focus ring in button();
│                        #   dont_ask(); info(), confirm(); Destructive.typed; failure details without reflow;
│                        #   agent_permission restyled; quit → Confirm when nothing runs; close() + closed() + window tests
├── toast.rs             # new: Toast, Kind, ToastQueue (plain) + unit tests; Toasts entity, clock, render,
│                        #   show(); window tests
├── banner.rs            # Place::{Window, Region, Panel}; warning tone with icon and bright text; panel look + tests
├── theme.rs             # PRIMARY_TINT, WARNING_TINT, BANNER_WARNING_BORDER, OVERLAY, TOAST_* sizes
├── sample.rs            # the texts of Dialogs.dc.html and Notifications.dc.html
├── visual.rs            # shot modes: dialog=<name>, toasts, banners
├── lib.rs               # apply_theme sets the overlay; Shell owns Toasts and renders the toast layer;
│                        #   region banner slot in the center column; mod toast
├── agent_sessions.rs    # waiting queue, next_permission; AgentPermission's new fields + SC-007 test
├── windows.rs           # its dialog goes through the frame; closed() reaches the window's shell
└── (23 files)           # window.push_notification(Notification::…) → toast::show(Toast::…), by the rule of R10:
                         #   agent_sessions, blame_view, branch_picker, chat, diff_toolbar, editing, editor,
                         #   general_view, git_panel, graph_view, history, image_view, lib, merge_view, palette,
                         #   permissions_view, rebase_view, searching, session_menu, tasking, terminals,
                         #   windows, workspace_actions

docs/ARCHITECTURE.md     # the UI section: one dialog frame, the toast (ours, not the library's), banner places
```

**Structure Decision**: everything stays in `coris_ui`, in the three modules that already hold
these pieces, plus `toast.rs` for the one piece that does not exist. Call sites reach the toast
through `toast::show(toast, window, cx)`, the shape `window.push_notification` has, so the move
is one line per site.

## Order of work

1. Tokens, sample texts and the `shot` modes, so every later step can be compared with the design.
2. The frame: levels, icons, default and focus ring, footer-left, overlay; window tests (US1, US2).
3. Variants: typed confirmation, error details, unsaved changes check, permission (US3).
4. Quit to the confirm level; `info()` and `confirm()`.
5. Toast: queue with unit tests, then the entity, layer and window tests (US4).
6. Move the 52 messages; remove the library notification from `coris_ui` (FR-008d, SC-009).
7. Banner places (US4.7, US4.8).
8. The permission queue (FR-008c, SC-007).
9. `docs/ARCHITECTURE.md`, the spec's Deviations table, the quality gates.

## Spec updates

- `013-dialogs` Deviations: destructive uses its own icon shape where the design repeats the
  warning triangle (R3). The Enter guard of the permission dialog is already there (FR-011a).
- `013-dialogs` State of the code: refreshed when the work lands.
- `036-multi-window` FR-007a: "Quit Coris?" with nothing running is the confirm level; "Quit" is
  the default and "Don't ask again" sits on the left of the footer (R5).
- `027-agent-sessions` US3.6: a request that arrives while a dialog is open waits and opens after
  it (R12); the dialog's title and text follow `013` US3.5.
- `014-settings-general`: in-app messages are the `013` toast; system notifications are unchanged.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| VI: `Place::Region` and `Place::Panel` are built before a real state uses them (their first uses are `004`'s merge banner and `027`'s removed worktree, both Part B) | FR-008b asks for the three places as shared pieces, and SC-008 checks them against `Notifications.dc.html` | Leaving them to the first owner would have each spec draw its own strip, which is what FR-001 and SC-009 exist to prevent; the cost here is one enum and one branch in `banner::render` |
