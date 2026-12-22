# Contract: the managed adapter folder and the registry check (061)

## Folder

```text
<data>/agents/<id>/                  # <data> = paths::user_data_dir()
├── <version>/                       # one npm prefix per installed version (R3)
│   └── node_modules/
│       ├── .bin/<bin>               # what Coris starts
│       └── <npm_package>/package.json   # "name" and "version" checked
├── .<version>.part/                 # an install in progress or cut off; never started
├── .<version>.old/                  # taken out of use, being deleted; never started
└── node_modules/                    # layout before 061; read, never written; removed by cleanup
```

- A folder is used only when its `package.json` names the built-in's package and its version
  equals the folder name, and the bin is executable.
- An install renames `.<version>.part` to `<version>` only after `npm` succeeded and the check
  above passed. If `<version>` already exists, the install is a no-op.
- Only the active version stays: the others are deleted after a successful install, except one a
  running adapter was started from, which goes when that process exits (data-model, Cleanup).
- `.part` and `.old` folders are deleted at start (not by a build from source), and a `.part` by the install that made it when it fails.

## Registry request

```text
GET https://registry.npmjs.org/-/package/<scope>%2f<name>/dist-tags
Accept: application/json
→ 200 {"latest": "<semver>", ...other tags ignored}
```

- Through `curl -fsSL --max-time 10`; no cookie, token or `.npmrc` value is sent (FR-011).
- `latest` missing, not semver, or with a pre-release part: no offer, no error shown.
- Any curl failure: silent for the automatic check, the reason for "Check now".

## Install command

```text
npm install --prefix <data>/agents/<id>/.<version>.part <npm_package>@<version> --no-audit --no-fund
```

Run with the login environment, stdin closed, as today's Install (`027` FR-002). Its last six
non-empty output lines are the failure reason.
