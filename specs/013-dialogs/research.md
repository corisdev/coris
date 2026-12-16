# Research: Alert dialogs, toast and banner

Read on 2026-12-17 from `main` at `v0.1.0-alpha.10`, `gpui-kit` 0.13 (`gpui-component` 0.13.0,
`gpui-base` 0.13.0) and `corisdev/coris-design` @ `adafc19`.

## R1. What exists

- `crates/coris_ui/src/dialog.rs` (1451 lines): `frame()` with `Level::{Info, Warning,
  Destructive, Error}`, `cancel_button`, `button`; 20 public dialogs on it. All 34 calls to the
  library's `open_dialog` are in this file; one more dialog is opened in `windows.rs`.
- `crates/coris_ui/src/banner.rs` (109 lines): `Banner { id, text, tone, action, dismiss }`,
  `Tone::{Warning, Info}`, one `render` for the window banner. Used by `lib.rs` (`Shell::banner`)
  and `update_model.rs`.
- Messages: 52 calls to the library's `window.push_notification` in 23 files of `coris_ui`
  (nearly all `Notification::warning`). `general_view.rs` also calls
  `notify-rust` for system notifications (`014`); that is a different thing and is not touched.
- `agent_sessions.rs` `show_permission_elsewhere`: returns when `window.has_active_dialog(cx)`;
  nothing opens the dialog later.
- `theme.rs`: `DIALOG_WIDTH` 440, `DIALOG_WIDTH_WIDE` 520, `DIALOG_ICON_SIZE` 32,
  `RADIUS_DIALOG` 12, `TEXT_DIALOG_TITLE` 15, `BANNER_HEIGHT` 34, `BANNER_WARNING` `#3b372d`,
  `BANNER_INFO`/`BADGE_INFO` `#2d3b4d`, `APPROVAL_BACKGROUND`, `APPROVAL_BORDER`, `AGENT`,
  `STATUS_BAR_HEIGHT` 26, `SIDEBAR_ICON_BAR_HEIGHT` 36. No toast token.
- `sample.rs` has no dialog, toast or banner text. `visual.rs` (the `shot` example) has no mode
  for them.

## R2. The frame stays on the library's dialog

**Decision**: keep `window.open_dialog` and `frame()`; extend `frame()` rather than build a modal.

**Rationale**: the library's `Root` already gives what FR-002 and FR-004 ask: an overlay, focus
kept inside (`restore_modal_focus`, Tab and Shift Tab cycle inside the dialog's focus scope), the
previous focus stored on open and given back on close (`previous_focused_handle`), Enter and
Escape through `on_ok` and `on_cancel`. The spec's Assumptions say the same.

**To set**: the overlay color comes from the library theme (`cx.theme().overlay`); `coris_ui`
does not set it today. `apply_theme` sets it to black at 50% from a new `theme::OVERLAY` token.

**Alternatives**: our own modal layer: rejected, it would rebuild focus trapping the library
already tests.

## R3. Levels, icons, tints

**Decision**: `Level` becomes `Info, Confirm, Warning, Destructive, Error, Permission`.

| Level | Icon | Icon color | Badge | Outline |
|---|---|---|---|---|
| Info | `Info` | `PRIMARY` | `PRIMARY_TINT` | `BORDER_STRONG` |
| Confirm | `CircleQuestionMark` | `PRIMARY` | `PRIMARY_TINT` | `BORDER_STRONG` |
| Warning | `TriangleAlert` | `WARNING` | `WARNING_TINT` | `BORDER_STRONG` |
| Destructive | `OctagonAlert` | `DANGER` | `REMOVED_BACKGROUND` | `BORDER_STRONG` |
| Error | `CircleX` | `DANGER` | `REMOVED_BACKGROUND` | `BORDER_STRONG` |
| Permission | `SquareTerminal` | `AGENT` | `APPROVAL_BACKGROUND` | `APPROVAL_BORDER` |

All six icons are in the `gpui-kit` asset set. New tokens in `theme.rs` (FR-009):
`PRIMARY_TINT` `#2d3b4d` and `WARNING_TINT` `#3b372d` (the values `BADGE_INFO` and
`BANNER_WARNING` have today; those two become aliases), `BANNER_WARNING_BORDER` `#6b5f3c`,
`OVERLAY`, and the toast sizes of R9.

**Design conflict**: `Dialogs.dc.html` draws the same triangle for warning, destructive and the
typed confirmation; only the color differs. FR-005 and US1.9 ask for one shape per level, and the
design's own rule says "Color is never the only signal". The spec wins: destructive gets
`OctagonAlert`. Recorded in the spec's Deviations table.

**Confirm**: the design draws a question mark in a circle; US1.5's "the icon is as in info" is
read as its colors.

## R4. Default button, Enter, Escape, focus ring

**Decision**: every dialog function names its default button. The default gets the initial focus
and Enter runs it (`on_ok`); Escape runs Cancel, or Close on the error level (`on_cancel`).
`frame()` takes the default's focus handle so the rule is in one place instead of in each dialog.

| Level | Default |
|---|---|
| Info, Confirm | the primary action |
| Warning, Destructive | Cancel |
| Error | the next step when there is one, else Close |
| Unsaved changes | Save |
| Permission | Allow once (see R8) |

**Focus ring**: 2 px `PRIMARY`, 2 px away, on the focused footer button (US2.1). GPUI has no
outline offset, so `button()` draws it as an absolutely placed child (inset −4, radius + 4, border
2) when its focus handle is focused; the footer layout does not move. The library button's own
ring is turned off for footer buttons so there is one ring.

**Alternatives**: the library ring as is: rejected unless it measures 2 px at 2 px in the
screenshot; decided by the first visual check, not by reading.

## R5. "Don't ask again" as a piece of the frame

**Decision**: `frame()` takes an optional footer-left element. `dont_ask()` builds the check box
of US1.5 (14 square, radius 3, `SUBTLE` outline on `SUNKEN`, label `MUTED` at 12; checked:
`PRIMARY` fill) and returns it with its `Rc<Cell<bool>>`. Only Confirm and Warning may pass a
footer-left check box; Destructive passes none (FR-006), checked by a `debug_assert!` in
`frame()`.

**Quit moves level**: `dialog::quit` uses `Level::Destructive` today and offers the box when
nothing runs, which FR-006 forbids. With nothing running nothing is lost, so that case becomes
`Level::Confirm`: "Quit" is the primary default, the box sits on the left of the footer, and
Enter quits. With sessions or terminal programs running it stays `Level::Destructive`, Cancel
default, no box (unchanged). "Restart to update" with nothing running follows the same rule
without the box. This changes `036` FR-007a's dialog (Enter cancelled before); see plan.md,
Spec updates.

**Storage**: nothing new. `startup.confirm_quit` and its Settings row exist (`036`), and
`coris_settings` already ignores a workspace layer that turns it off
(`layers.rs`, test at `startup.confirm_quit`). Each later question adds its own setting in its
own spec (FR-010a).

## R6. Typed confirmation

**Decision**: `Destructive` gains `typed: Option<SharedString>`, the name to type. When set, the
body shows the label and a 30-high `Input` (the library input `Add Tag` already uses) in the code
font, and the destructive button is disabled at 45% until the text equals the name exactly (no
trimming, no case folding). Cancel stays the default, so Enter cancels even when the text matches.

**First use**: sample data only (Part A). `agent_sessions.rs` "Remove worktree?" keeps the
branch, so it does not need it; deleting a worktree with its branch is Part B (`coris_agent`
worktrees).

## R7. Error details

Built by `004`. Gaps against FR-007: the raw output wraps today. It gets `whitespace_nowrap` per
line inside a block that scrolls both ways with a maximum height, so long output neither reflows
nor pushes the footer off the window. Width already follows the toggle (440 or 520).

## R8. Agent permission variant

**Decision**: `agent_permission` moves from `Level::Warning` to `Level::Permission`
(`APPROVAL_BORDER` outline, `AGENT` on `APPROVAL_BACKGROUND`). `AgentPermission` gains `agent`,
`session` and `folder` so the title reads "<agent> wants to run a command" and the text names the
session and its folder in the code font, then "The session is waiting for your answer.". The
command block gets its `BORDER` outline. "Open session" becomes a `PRIMARY` text link at 12 on the
left of the footer (the footer-left slot of R5); Deny is neutral; "Allow once" has the `AGENT`
fill and is the default. Escape denies nothing: it closes the dialog and the request stays in its
card, as today.

**Enter guard, constitution III** (decided with the owner on 2026-12-17, spec FR-011a): this
dialog opens by itself, possibly while the user types; with "Allow once" as the default, an Enter
meant for the composer would approve a command. The permission variant therefore ignores Enter
for its first 500 ms: `agent_permission` records the time it opened, and its `on_ok` returns
`false` (the dialog stays, nothing is decided) until 500 ms have passed. Clicks and Escape are
not delayed. The focus ring is on "Allow once" from the start; no countdown is drawn. The delay
is a constant in `dialog.rs`; the window test advances the test executor's clock. A
deviation from the design, recorded in the spec.

## R9. Toast: our own, not the library's notification

**Decision**: a new `crates/coris_ui/src/toast.rs` with a plain queue (`ToastQueue`, no GPUI
type, unit tested with supplied times) and a per-window `Entity<Toasts>` that renders it.

**Rationale**: the library's `NotificationList` stacks as Sonner does (overlapping layers that
expand on hover), has no "+N more" line, and runs the timers of toasts that are not shown. The
spec needs a flat stack of 3, a count line, a 5 s that starts when a collapsed toast gets a
place and when an open dialog closes, and one toast for a repeated message with its time
restarted. `NotificationSettings` (placement, margins, `max_items`, width) cannot express these,
and its margins are theme-wide while ours depend on whether the right sidebar is open.

**Queue rules** (FR-008, FR-008a, edge cases):

- Shown: the 3 newest; older ones are hidden and counted in "+N more" above the stack.
- A toast's 5 s run only while it is shown, the pointer is not over it and no dialog is open.
- Error toasts have no time; they leave when dismissed (× or Details).
- Pushing a toast equal to one that is queued (same kind, text and second line) restarts that
  toast's time and adds nothing.
- When a shown toast leaves, the newest hidden one takes a place and its time starts.

**Clock**: one task per window ticks every 100 ms while a timed toast is shown, as the library's
list does; it stops when none is left. Window tests drive it with the test executor's clock.

**Layer**: the shell renders the stack in a `deferred` element with a priority above the library's
dialog layers (which use 11 + open dialogs), so a toast is readable over the overlay; while
`window.has_active_dialog(cx)` the toast buttons take no clicks (edge case 2).

**Place**: right 16, width 340, gap 8; bottom = `STATUS_BAR_HEIGHT` + 12, plus
`SIDEBAR_ICON_BAR_HEIGHT` when the right sidebar shows (26 + 36 + 12 = 74, the design's
`bottom: 74px`). Shadow `0 8px 24px` black at 35%.

**Reaching it**: `toast::show(toast, window, cx)` finds the window's `Entity<Toasts>` in a GPUI
global keyed by window id, registered when a `Shell` is built and removed when its window closes.
The 52 call sites have a window and an app context, no shell. A window without a shell (a view
test that builds only its `Root`) gets its entity on first use, so tests can read what was shown.

**Alternatives**: restyle the library notification through `content()` and its settings:
rejected, see Rationale. Keep both looks: rejected by FR-008d and SC-009.

## R10. Moving the 52 messages

**Rule**: a message that says an action failed becomes an error toast (title: what failed; second
line: the reason; "Details" only when there is output to show, opening `dialog::failure`). Any
other message becomes a note: an event toast without an action, gone after 5 s.

**Consequence**: most of them are warnings about a failure ("Could not save the setting: …") and will
now stay until dismissed, where they left after 5 s. That is what US4.5 asks. Each site is
classified in tasks.md; `gpui_kit::component::notification` is then unused in `coris_ui`.

**Undo**: no site offers Undo today. Which actions get it is each owner's decision (Assumptions);
this feature ships the toast with the action and shows it with sample data.

## R11. Banners in three places

**Decision**: `Banner` gains `place: Place::{Window, Region, Panel}`; `render` draws all three.

- Window (exists): full width under the title bar. Fixed to US4.7: a `WARNING` icon and the text
  in `FOREGROUND_BRIGHT` (today the warning tone has no icon and `WARNING` text).
- Region: the same 34-high strip, as the first child of a center column under its tab bar. The
  column asks its tab for a banner; closing the tab removes it.
- Panel: first item of a panel, inset 8, radius 6, `BANNER_WARNING_BORDER` outline; `dismiss` is
  ignored for this place.

**Uses in this feature**: the window banner's two real uses stay. Region and panel banners have
no real state to show yet (merge in progress is `004`, a removed worktree is `027`); they are
shown with sample data through the `shot` example and window tests, and their owners adopt them
in Part B. See Complexity Tracking.

## R12. One dialog at a time, and the queue

**Decision**: `AgentSessions` keeps `waiting: VecDeque<SessionId>`. `show_permission_elsewhere`
pushes the session (once) instead of returning when a dialog is open. When a dialog closes, the
shell calls `next_permission`: it pops ids, oldest first, skipping any whose request is no longer
pending or whose session is now on screen, and opens the dialog for the first that remains.

**Knowing a dialog closed**: `frame()` sets the library's `on_close`, which runs after `on_ok`
and `on_cancel`; buttons that call `window.close_dialog` themselves go through a `close()` helper
in `dialog.rs` that does the same. Both end in `dialog::closed(window, cx)`, which finds the
window's shell through `windows::Windows` (`036`) and defers `next_permission`. The same call
tells `Toasts` that timers may run again (R9).

**Other requesters**: a dialog the user asks for cannot be requested while one is open (the open
one is modal), so only permission requests queue. No general queue is built (constitution VI).

## R13. Sample data and visual checks

`sample.rs` gets the texts of `Dialogs.dc.html` and `Notifications.dc.html` (titles, bodies,
command, git output, the three toasts, the three banners). `visual.rs` gets
`dialog=<info|confirm|warning|destructive|typed|error|error-open|unsaved|permission>`, `toasts`
and `banners`, which open them over the sample window for SC-002 and SC-008.

## R14. Tests

- Unit (`toast.rs`): the queue rules of R9 with supplied times.
- Window (`dialog.rs`): per level, Enter runs the default, Escape cancels, Tab stays inside,
  focus returns (SC-003); the typed confirmation (SC-004); the details toggle width and Copy.
- Window (`toast.rs`): gone after 5 s, kept while hovered, error kept, fourth collapses into
  "+1 more", a toast under an open dialog keeps its time (SC-006).
- Window (`agent_sessions.rs`): two requests, two dialogs in turn; an answered one opens none
  (SC-007); Enter in the first 500 ms of the permission dialog does nothing, then allows once
  (SC-007a). The existing `a_request_in_another_session_opens_the_dialog` and
  `escape_denies_and_a_click_on_a_button_decides` keep passing.
- Window (`windows.rs` or `editing.rs`): Quit with nothing running is the confirm level, the box
  writes `startup.confirm_quit` only on Quit.
- SC-009: `grep -rn "push_notification\|component::notification" crates/coris_ui/src` is empty.
