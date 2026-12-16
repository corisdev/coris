# Data model: Alert dialogs, toast and banner

All types live in `coris_ui` (`dialog.rs`, `toast.rs`, `banner.rs`). Nothing is stored: no table,
no setting, no file. `startup.confirm_quit` (`036`) is the only setting a dialog of this feature
writes, and it exists.

## Dialog (`dialog.rs`)

| Field | Type | Notes |
|---|---|---|
| level | `Level` | `Info, Confirm, Warning, Destructive, Error, Permission`; decides icon, tints, outline (research R3) |
| width | `f32` | `DIALOG_WIDTH`, or `DIALOG_WIDTH_WIDE` while error details are open |
| title | `SharedString` | says what is asked or what failed |
| body | element | text; names in the code font; the variant's extra |
| footer_left | optional element | "Don't ask again", "Don't save", or "Open session" |
| footer | buttons | right aligned, 10 apart |
| default | `FocusHandle` | the button that has the focus on open and that Enter runs |

Rules:

- Default per level: research R4. `Destructive` and `Warning`: Cancel.
- `Destructive` never has a "Don't ask again" check box (FR-006).
- One dialog is open at a time (FR-008c).

### Variants (structs passed to the public functions)

| Struct | Change | Fields |
|---|---|---|
| `Destructive` | + `typed` | `title`, `names`, `consequence`, `confirm`, `on_confirm`, `typed: Option<SharedString>` (the exact text that enables `confirm`) |
| `Failure` | none | `title`, `message`, `details`, `next` |
| `SaveChanges` | none | `title`, `body`, `save`, `on_save`, `on_discard` |
| `AgentPermission` | + `session`, `folder` | `title` (built by the caller), `session`, `folder`, `detail`, `on_open`, `on_deny`, `on_allow` |
| `Confirm` (new) | | `title`, `body`, `confirm`, `on_confirm: Rc<dyn Fn(bool, &mut Window, &mut App)>` (the flag is the check box), `dont_ask: bool` (offer the box) |
| `Info` (new) | | `title`, `lines`, `primary: (label, Action)`, `later: Option<label>` |

### Dialog result

There is no result type: each button runs the callback its caller gave (`on_confirm`, `on_save`,
`on_discard`, `on_allow`, …) after the dialog closes, as today. The check box state is the `bool`
of `Confirm::on_confirm`; the typed text is never reported, only whether it matched.

## Toast (`toast.rs`)

| Field | Type | Notes |
|---|---|---|
| kind | `Kind` | `Done` (`success` check), `Event` (the caller's icon), `Error` (`danger` circle with a cross) |
| text | `SharedString` | first line, `FOREGROUND_BRIGHT` |
| detail | `Option<SharedString>` | second line, `MUTED` at 12 |
| icon | `Option<IconName>` | `Event` only |
| action | `Option<(SharedString, Handler)>` | "Undo", "Open", "Details"; pressing it runs the handler and closes the toast |

`Handler` is `Rc<dyn Fn(&mut Window, &mut App)>`, the type `banner.rs` already has.

### ToastQueue (plain Rust, no GPUI)

| Field | Type | Notes |
|---|---|---|
| items | `Vec<Entry>` | oldest first |
| Entry.id | `u64` | stable id, used for element ids `toast-<id>` |
| Entry.key | `(Kind, text, detail)` | equality for "the same toast twice" |
| Entry.left | `Option<Duration>` | time left; `None` for `Error` |

Operations: `push(key, now) -> id` (restarts an equal entry), `dismiss(id)`,
`tick(elapsed, hovered: Option<id>, paused: bool) -> Vec<id>` (ids that left),
`shown() -> &[Entry]` (the 3 newest), `hidden() -> usize`.

State of one entry:

```text
hidden ──(a place frees)──▶ shown, counting ──(5 s, not hovered, no dialog)──▶ gone
                              │   ▲
                 hover/dialog │   │ pointer leaves / dialog closes
                              ▼   │
                            shown, paused
any state ──(dismiss, action)──▶ gone          Error: shown, never counting
```

## Banner (`banner.rs`)

| Field | Type | Notes |
|---|---|---|
| id | `&'static str` | element id; buttons are `<id>-action`, `<id>-dismiss` |
| place | `Place` (new) | `Window`, `Region`, `Panel` |
| tone | `Tone` | `Warning`, `Info` |
| text | `String` | the lasting state |
| action | `Option<(SharedString, Handler)>` | one action in `PRIMARY` |
| dismiss | `Option<Handler>` | ignored for `Place::Panel` |

A banner has no lifetime of its own: its owner returns `Some` while the state lasts and `None`
when it ends. At most one per place. The window has its slot (`Shell::banner`); a region or panel
banner is rendered by the view that owns its state, when the first such state exists.

## Waiting request (`lib.rs`)

`Shell.waiting_permissions: VecDeque<SessionId>`: sessions whose permission dialog was asked for while
another dialog was open, oldest first, each at most once. An id leaves the queue when its dialog
opens or when, at its turn, its request is no longer pending or its session is on screen
(research R12). Nothing is persisted; the request itself stays in `coris_agent`.
