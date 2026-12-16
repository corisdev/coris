# UI contract: Alert dialogs, toast and banner

What `coris_ui` offers to the specs that open a dialog, show a message or keep a banner. Sizes and
colors are in spec.md; types are in data-model.md.

## Dialogs (`crate::dialog`)

Every function opens one modal dialog over the window and returns at once; the caller's callbacks
run after the dialog has closed.

| Function | Level | Default (Enter) | Escape | Footer left |
|---|---|---|---|---|
| `info(Info, …)` (new) | Info | the primary action | Later | |
| `confirm(Confirm, …)` (new) | Confirm | the primary action | Cancel | "Don't ask again" when `dont_ask` |
| `trust_*`, `run_task`, `switch_refused`, … | Warning | Cancel | Cancel | the dialog's own check box, if any |
| `destructive(Destructive, …)` | Destructive | Cancel | Cancel | never |
| `destructive` with `typed` | Destructive | Cancel | Cancel | never; the confirm button is disabled until the text matches exactly |
| `failure(Failure, …)` | Error | the next step, else Close | Close | |
| `save_changes(SaveChanges, …)` | Warning | Save | Cancel | "Don't save" |
| `agent_permission(AgentPermission, …)` | Permission | Allow once, ignored for the first 500 ms | closes; the request stays in its card | "Open session" |
| `quit(…)`, nothing running | Confirm | Quit / Restart | Cancel | "Don't ask again" (Quit only) |
| `quit(…)`, `close_window`, `close_terminal`, something running | Destructive | Cancel | Cancel | never |

Rules for callers:

- Button labels are verbs that name the result ("Discard 3 files", "Pause and switch"). Never
  "Yes" or "OK" for a choice.
- If the action can be undone, do not open a dialog: do it and call `toast::show` with Undo.
- A caller that offers "Don't ask again" owns a user-layer setting for it and a Settings row that
  turns the question back on; it writes the setting only in `on_confirm(true, …)`.
- The form dialogs (`add_tag`, `rename_branch`, `remote_form`, `merge`, `reset`) keep their
  functions and behavior; they get the frame's focus ring and overlay with everyone else.

### Element ids (for window tests)

| Id | Element |
|---|---|
| `dialog` | the box (the library's id) |
| `dialog-cancel` | Cancel, Close, Later |
| `dialog-confirm` | the accepting button of any level |
| `dialog-discard` | "Don't save" |
| `dialog-dont-ask` | the "Don't ask again" check box |
| `dialog-typed` | the typed confirmation field |
| `dialog-details`, `dialog-copy` | the error details toggle and Copy |
| `dialog-open-session`, `dialog-deny`, `dialog-allow` | the permission variant |

Ids that exist today keep their names.

### One at a time

A permission request that arrives while a dialog is open opens no dialog. Its session keeps its
card and its "needs you" mark. When the open dialog closes, the oldest waiting request that is
still pending, and whose session is still not on screen, opens its dialog.

## Toasts (`crate::toast`)

```text
toast::show(Toast, window, cx)
Toast::done(text)                 success check, 5 s
Toast::event(icon, text)          the caller's icon, 5 s
Toast::note(text)                 info icon, 5 s: worth knowing, not a failure
Toast::error(text)                danger icon, × to dismiss, stays
  .detail(line)                   second line
  .action(label, handler)         one action; pressing it runs the handler and closes the toast
```

| Kind | Leaves | Typical action |
|---|---|---|
| Done | after 5 s shown, or on its action | Undo |
| Event | after 5 s shown, or on its action | Open |
| Error | on × or on its action | Details (opens `dialog::failure` with the output) |

- The 5 s do not run while the pointer is over the toast, while the toast is collapsed into
  "+N more", or while a dialog is open.
- At most 3 show, newest at the bottom; the rest are the count line "+N more".
- Showing a toast equal to one already there restarts its time and adds nothing.
- While a dialog is open the toasts are visible above the overlay and take no clicks.

Which message is which kind: a message that an action failed is `Toast::error` (text: what
failed; detail: why or where); every other message is `Toast::note`.

Element ids: `toasts` (the stack), `toast-<id>`, `toast-<id>-action`, `toast-<id>-dismiss`,
`toasts-more`.

## Banners (`crate::banner`)

| Place | Where | Asked from | Dismiss |
|---|---|---|---|
| `Place::Window` | under the title bar, full width | `Shell::banner` (exists) | optional × |
| `Place::Region` | under the tab bar of one center column | the column's tab on screen | optional × |
| `Place::Panel` | first item of a panel, inset 8, radius 6 | the panel | none |

The owner returns `Some(Banner)` while its state lasts. At most one per place; when two states
compete for the window banner the existing order of `Shell::banner` decides.

Element ids: the banner's `id`, `<id>-action`, `<id>-dismiss` (as today).

## Visual checks (`shot` example)

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> dialog=<name>
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> toasts
cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> banners
```

`<name>`: `info`, `confirm`, `warning`, `destructive`, `typed`, `error`, `error-open`, `unsaved`,
`permission`. The content is the design's, written in the `shot` modes of `visual.rs`. `banners`
ignores the folder and draws one banner of each place in a 400 wide column.
