# Contract: `coris` in a terminal

```text
Usage: coris [options] [paths...]

  coris .                     Open the current folder
  coris src/main.rs:42        Open a file at a line (file:line[:column])
  coris api web               Open two folders in one workspace

Options:
  -n, --new-window            Open in a new window
  -r, --reuse-window          Open in the last active window
  -a, --add <folder>          Add a folder to the last active window
  -d, --diff <file> <file>    Compare two files
  -w, --wait                  Wait until the files are closed
  -v, --version               Print the version
  -h, --help                  Print this help
```

Short options do not combine (`-nw` is unknown). `--` ends the options.

| Exit | When | Output |
|---|---|---|
| 0 | accepted; with `--wait`, all tabs closed or Coris quit normally | nothing; `-a` prints `Added <folder> to <workspace>.`, or `<folder> is already in <workspace>.` |
| 1 | could not be done | `coris: <reason>` on the error output |
| 2 | wrong options | `coris: <reason>`, then `Try 'coris --help'.` on the error output |

| Reason | Text |
|---|---|
| Missing path | `<path>: no such file or folder` |
| Unknown option | `unknown option '<option>'` |
| Excluding options | `<a> and <b> cannot be used together` |
| `--wait` with no file | `--wait needs a file` |
| `-d` without two files | `--diff needs two files` |
| `-a` without one folder | `--add needs one folder` |
| A workspace file with anything else | `a workspace file opens alone` |
| No desktop, Coris not running | `Coris needs a desktop session` |
| Did not start | `Coris did not start` |
| `-r --wait`, and the user pressed Cancel | `cancelled` |
| No answer in 10 s | `Coris is not answering` |
| Coris ended while waited for | `Coris closed unexpectedly` |
| Other version of the channel | `Coris was updated; restart it to use this command` |
| Socket path too long | `the data folder's path is too long: <path>` |

- `--version` prints `coris <version>`, as today; `--help` and `--version` never
  look for a running Coris.
- "No desktop" on Linux: none of `WAYLAND_DISPLAY`, `WAYLAND_SOCKET`, `DISPLAY` is
  set. On macOS: `open` failed.

Hidden: `--app`, `--app-for-command` (research R1), `--update-helper`,
`--after-update` (`045`).

Read from the environment: `CORIS_EXE`, `CORIS_WINDOW`, `CORIS_AGENT`
(research R10).
