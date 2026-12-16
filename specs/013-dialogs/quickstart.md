# Quickstart: Alert dialogs, toast and banner

Validation walk for `013`. Automated checks first, then the screenshots against the design, then a
short manual walk. Behavior is in [contracts/ui.md](./contracts/ui.md); the rules of the toast
queue are in [research.md](./research.md) R9.

## Automated

```sh
cargo test -p coris_ui toast
cargo test -p coris_ui dialog
cargo test -p coris_ui banner
cargo test -p coris_ui a_request_in_another_session
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Expected: the tests of research R14 pass (SC-001, SC-003, SC-004, SC-006, SC-007).

```sh
grep -rn "push_notification\|component::notification" crates/coris_ui/src
```

Expected: no output (SC-009).

## Screenshots (SC-002, SC-008)

Prerequisite: `../coris-design` at the commit in the spec's Design reference; a git folder `A`.

```sh
for d in info confirm warning destructive typed error error-open unsaved permission; do
  cargo run -p coris_ui --features visual-test --example shot -- A /tmp/dialog-$d.png dialog=$d
done
cargo run -p coris_ui --features visual-test --example shot -- A /tmp/toasts.png toasts
cargo run -p coris_ui --features visual-test --example shot -- A /tmp/banners.png banners
```

Compare with `screens/Dialogs.dc.html` and `screens/Notifications.dc.html` at 1440×900:

- every dialog 440 wide (`error-open`: 520), radius 12, icon 32, buttons 28 high, 10 apart, the
  default button with a 2 px ring 2 px away, the overlay black at 50%;
- each level has its own icon shape; the permission dialog has the `approval-border` outline;
- three toasts, 340 wide, 8 apart, 16 from the right edge, 12 above the right sidebar's icon bar;
- `banners`: a window and a region banner as 34 high strips, a panel banner inset 8 with
  radius 6, an outline and no ×.

## Manual

Prerequisites: `cargo run -p coris -- A`; an agent installed (or the fake agent); two sessions.

1. Change a file, then Discard it in Source Control: "Discard changes in 1 file?" opens with the
   focus ring on Cancel. Enter cancels; the file is still changed. Open it again, Tab to
   "Discard 1 file", Tab again: focus is back on Cancel, never outside the dialog. Escape: closed,
   and the focus is where it was (US2).
2. Make a push fail (a remote ahead of the branch): the error dialog names what failed. Open
   Details: the dialog grows to 520 and the output keeps git's lines; Copy puts it on the
   clipboard; Escape closes (US3.2, US3.3).
3. Edit a file and close its tab: "Save changes to <file>?" with "Don't save" alone on the left
   and Save as the default (US3.4).
4. Quit with nothing running: "Quit Coris?" in the confirm level, "Quit" with the ring,
   "Don't ask again" on the left. Check it and Cancel: asked again next time. Check it and Quit:
   not asked again; Settings › General › Confirm before quitting turns it back on (US5.2).
5. Start a long turn and quit: the destructive level, Cancel default, no check box (FR-006).
6. Show session 1; make sessions 2 and 3 each ask for a permission: one dialog (session 2's)
   with the agent colors. Press Enter the moment it appears: nothing happens; a second later
   Enter allows once (FR-011a). Deny the next one: session 3's dialog opens next. Repeat, and while the first
   dialog is open let session 3's agent cancel its request (stop its turn from another window or
   let it time out): after the first dialog closes, no second one opens (US5.3, SC-007).
7. Trigger a message that is not a failure (for example copy a path): a toast bottom right, gone
   after 5 s. Trigger it again and hover the toast: it stays while the pointer is over it and
   leaves after the pointer has gone (US4.2).
8. Trigger a failure that needs no decision (save a setting to a read-only file): an error toast
   that stays; × dismisses it. Trigger four messages quickly: three show and "+1 more" sits above
   them (US4.4, US4.5).
9. With a toast showing, open any dialog: the toast is readable over the overlay, its buttons do
   nothing, and it is still there 5 s after the dialog closes, not before (Edge Cases).
10. Have an update ready (`045`): the window banner under the title bar, with its icon, text in
    the bright color and its action (US4.7, US4.8).
