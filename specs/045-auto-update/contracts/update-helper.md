# Contract: the update helper (045)

Not a user interface. Started by Coris itself as it exits, after "Restart to update" (mode
`restart`) or, with "Install updates automatically" On, after a quit while an update is ready
(mode `quit`).

## Start

The running executable is copied to `<data>/update/helper` and run as:

```text
<data>/update/helper --update-helper <data>/update/pending.json
```

with stdin a pipe whose write end the parent holds until it exits. The helper handles this flag
first in `main`, before any UI or settings code, and never opens a window. `main` also answers
`--version` (prints `coris <version>` and exits 0) before any UI code; the helper uses it in mode
`quit`.

## `pending.json`

```json
{
  "version": "0.1.0-alpha.7",
  "mode": "restart",
  "kind": "mac-app",
  "target": "/Applications/Coris.app",
  "staged": "/Applications/.coris-update-1234/Coris.app",
  "previous": "/Applications/Coris.app.previous",
  "launch": "/Applications/Coris.app/Contents/MacOS/coris",
  "result": "<data>/update/update-result.json"
}
```

`mode` is `restart` or `quit`. `kind` is `mac-app` or `appimage`; for `appimage`, `target`,
`staged`, `previous` and `launch` are files (`launch` equals `target`). All paths are absolute.

## Steps

1. Read the pipe until end of file (the parent has exited).
2. Create `<data>/update/swap.lock`, then rename `target` to `previous`, then `staged` to
   `target`, then delete `swap.lock` and the now empty staging folder (the parent of `staged`). On any error (including a rename the system refuses, such as
   macOS App Management): undo what was done, delete `swap.lock`, write the result below with
   `ok: false` and the reason (plus `refused: true` when the system refused the rename: permission
denied), and in mode `restart` start `launch` (the old app); go to step 6.
3. Mode `restart`: start `launch` with the argument `--after-update` (no shell,
   no inherited stdin; stdout and stderr to null) and keep its handle. For 10 seconds, poll it. If
   it ends with a non-zero status or a signal, it failed. A clean exit (status 0) is not a failure.
4. Mode `quit`: run `launch --version` (10 s limit). It failed unless it exits 0 and prints
   `coris <version>` for the offered version.
5. On failure: rename `target` to `<target>.failed`, `previous` back to `target`, delete
   `.failed`, write `ok: false`, then in mode `restart` start `launch` with
   `--after-update`. On success: delete `previous`, write `ok: true`.
6. Delete its own copy (`<data>/update/helper`), then `pending.json`, and exit.

On a failure the result is written before the old app is started, so that app reads it at its own
start. On success in mode `restart` it is written after the watch, so the new app reads it at its
next start (its ready folder is already gone: a kept update that is not newer is deleted).

## `--after-update`

An argument, not an environment variable, so the terminals and agents of that run do not
inherit it. A start with it reopens the windows of the last session once, whatever
`startup.open` says (spec Clarifications), and does not remove leftovers (the helper is still at
work). Any other start ignores it. A version older than 045 never receives it: rollback starts the
version that ran the helper.

## `update-result.json`

```json
{ "version": "0.1.0-alpha.7", "ok": false, "reason": "the new version exited with status 101" }
```

The next start reads it once, deletes it, and on `ok: false` records the version as `failed` and
shows "Update to X failed" in the banner. On `ok: true` it also deletes the `ready` folder. A
result with `"refused": true` (the system refused a rename; the ready folder is untouched) records
nothing: the start shows the reason, treats the install as announce-only for that run and keeps
the update ready.

## `swap.lock`

Exists only while the renames run (milliseconds). A Coris that starts and finds it waits up to 5
seconds for it to disappear, then starts normally; a lock older than 30 seconds is stale and is
removed without waiting. It is a separate file from `pending.json` so the app the helper starts
never waits for the helper.

## Guarantees tested

Failed rename → old app intact. Refused rename → old app intact, `ok: false` with the reason. New
app that fails at once → old app restored and started. New app that exits cleanly → no rollback.
New app that stays → `previous` removed. Mode `quit` with a binary that reports another version →
old app restored, nothing started. All with temporary folders and a small test program as the
"app".
