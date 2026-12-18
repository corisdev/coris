# Contract: `lsp` settings keys

JSON with comments, in the three layers of `docs/ARCHITECTURE.md` (user
`~/.config/coris/settings.json`, workspace file `settings`, project `<folder>/.coris/settings.json`).
Nearest layer wins per key.

```jsonc
{
  "lsp": {
    "folders": {                           // user layer only: the folder switches
      "/Users/me/src/api": {               // a folder's full path, as the trusted folder records
        "enabled": true,                   // folder switch; default false
        "servers": { "taplo": { "enabled": false } } // lasting Turn off from Settings
      }
    },
    "auto_download": true,                 // user layer only; default true
    "servers": {
      "rust-analyzer": {
        "enabled": true,                   // default true; false: off in every folder without its own switch
        "path": "/opt/ra/rust-analyzer",   // optional: use this program
        "args": []                         // optional
      },
      "taplo": { "enabled": false },
      "gopls": {                           // declared: has "command"
        "command": "gopls",
        "args": ["serve"],
        "extensions": ["go"],
        "file_names": ["go.mod"]
      }
    }
  }
}
```

| Key | Type | Written by Coris |
|---|---|---|
| `lsp.folders.<path>.enabled` | bool | status bar Start/Stop, PROBLEMS link, palette, Settings switch; user layer only |
| `lsp.folders.<path>.servers.<n>.enabled` | bool | Settings Turn on / Turn off; user layer only |
| `lsp.auto_download` | bool | never (hand-edited); user layer only, other layers ignored |
| `lsp.servers.<n>.enabled` | bool | never (hand-edited); `false` turns the server off in every folder that has no switch of its own for it (`lsp.folders.<path>.servers.<n>.enabled` wins) |
| `lsp.servers.<n>.path`, `.args` | string, string[] | never |
| `lsp.servers.<n>.command`, `.extensions`, `.file_names` | string, string[] | never |

In a folder that is not trusted none of these starts anything (FR-026, as Zed); they apply once the
folder is trusted.

`lsp.folders` is in `USER_ONLY`: a workspace file or a folder's `.coris/settings.json` that sets it
is ignored, so a repository cannot turn its own servers on. There is no top-level `lsp.enabled`
(changed on 2026-12-18; it was written into the folder's file).

Writes go through `SettingsStore::write_lsp_switch(folder, server, on)`, which writes the whole
`lsp.folders` object in the user file (a path holds dots, so it cannot be part of a dotted key);
the rest of the file and its comments are kept, comments inside `lsp.folders` are not. Nothing is
ever written inside a folder. Invalid values: the key is ignored and the error shown as for other
settings; the switch reads the last valid value.
