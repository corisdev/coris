# Contract: `mcp.servers` in settings files

The same key in `~/.config/coris/settings.json` (User), the workspace file's `settings` (Workspace) and `<folder>/.coris/settings.json` (Folder).

```jsonc
{
  "mcp": {
    "servers": [
      {
        "name": "issue-tracker",
        "command": "npx",
        "args": ["-y", "issue-tracker-mcp"],
        "env": { "TRACKER_TOKEN": "${env:TRACKER_TOKEN}" },
        "tools_off": ["delete_issue"]
      },
      {
        "name": "payments-docs",
        "url": "https://mcp.example-pay.com/mcp",
        "transport": "http",
        "headers": { "Authorization": "Bearer ${env:PAY_TOKEN}" }
      },
      // A folder turning off a server from a broader level:
      { "name": "browser", "enabled": false }
    ]
  }
}
```

- Coris writes the whole list back with `SettingsStore::write`, so other keys, comments outside the list and indentation stay.
- `${env:NAME}`: the login environment's `NAME` at start. `${input:id}`: reserved for the keychain spec.
- Add server writes `command`/`args` (stdio, npm → `npx -y <pkg>`, pip → `uvx <pkg>`, Docker → `docker run -i --rm <image>`) or `url`/`transport`, and `name`. It never writes `env` or `headers`.

## ACP (what agents receive)

`mcpServers` on `session/new|load|resume|fork`; for Claude Code also `_meta.claudeCode.options.disallowedTools` (research R2).
