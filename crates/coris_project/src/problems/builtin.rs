//! The matchers Coris has, written as `tasks.json` would write them, so one
//! reader serves both (`076` research R3).

/// By the name a task uses.
pub(super) const NAMED: &str = r#"{
  "$rustc": [
    { "pattern": [
      { "regexp": "^(warning|warn|error)(?:\\[(.*?)\\])?: (.*)$", "severity": 1, "code": 2, "message": 3 },
      { "regexp": "^[\\s->=]*(.*?):(\\d+):(\\d+)\\s*$", "file": 1, "line": 2, "column": 3 }
    ] },
    { "pattern": { "regexp": "^(.+?\\.rs):(\\d+):(\\d+): (error|warning)(?:\\[(.+?)\\])?: (.*)$",
      "file": 1, "line": 2, "column": 3, "severity": 4, "code": 5, "message": 6 } }
  ],
  "$rustc-watch": {
    "base": "$rustc",
    "background": { "beginsPattern": "^\\[Running\\b", "endsPattern": "^\\[(Finished running|Command was)\\b" }
  },
  "$tsc": { "pattern": {
    "regexp": "^([^\\s].*)[\\(:](\\d+)[,:](\\d+)(?:\\):\\s+|\\s+-\\s+)(error|warning|info)\\s+TS(\\d+)\\s*:\\s*(.*)$",
    "file": 1, "line": 2, "column": 3, "severity": 4, "code": 5, "message": 6 } },
  "$tsc-watch": {
    "base": "$tsc",
    "background": {
      "beginsPattern": "(Starting compilation in watch mode|Starting incremental compilation)\\.\\.\\.$",
      "endsPattern": "(Compilation complete|Found \\d+ errors?)\\. Watching for file changes\\.$" }
  },
  "$eslint-compact": { "pattern": {
    "regexp": "^(.+):\\sline\\s(\\d+),\\scol\\s(\\d+),\\s(Error|Warning|Info)\\s-\\s(.+)\\s\\((.+)\\)$",
    "file": 1, "line": 2, "column": 3, "severity": 4, "message": 5, "code": 6 } },
  "$eslint-stylish": { "pattern": [
    { "regexp": "^((?:[a-zA-Z]:)*[./\\\\]+.*?)$", "kind": "location", "file": 1 },
    { "regexp": "^\\s+(\\d+):(\\d+)\\s+(error|warning|info)\\s+(.+?)(?:\\s\\s+(.*))?$",
      "line": 1, "column": 2, "severity": 3, "message": 4, "code": 5, "loop": true }
  ] },
  "$gcc": { "pattern": {
    "regexp": "^(.*?):(\\d+):(\\d*):?\\s+(?:fatal\\s+)?(warning|error):\\s+(.*)$",
    "file": 1, "line": 2, "column": 3, "severity": 4, "message": 5 } },
  "$go": { "pattern": {
    "regexp": "^(?:[^:]*: )?((?:.:)?[^:]*):(\\d+)(?::(\\d+))?: (.*)$",
    "file": 1, "line": 2, "column": 3, "message": 4 } }
}"#;

/// Tried when a task names no matcher: the full form of each tool only
/// (FR-002).
pub(super) const UNNAMED: &str = r#"[
  { "pattern": [
    { "regexp": "^(warning|error)(?:\\[([A-Za-z0-9_:]+)\\])?: (.+)$", "severity": 1, "code": 2, "message": 3 },
    { "regexp": "^\\s*--> (.+?):(\\d+):(\\d+)$", "file": 1, "line": 2, "column": 3 }
  ] },
  { "pattern": { "regexp": "^(\\S.*?\\.rs):(\\d+):(\\d+): (error|warning)(?:\\[([A-Za-z0-9_:]+)\\])?: (.+)$",
    "file": 1, "line": 2, "column": 3, "severity": 4, "code": 5, "message": 6 } },
  "$tsc-watch",
  "$eslint-compact",
  { "pattern": [
    { "regexp": "^((?:/|\\.{1,2}/|[a-zA-Z]:\\\\).+\\.\\w+)$", "kind": "location", "file": 1 },
    { "regexp": "^\\s+(\\d+):(\\d+)\\s+(error|warning)\\s+(.+?)(?:\\s\\s+(\\S+))?$",
      "line": 1, "column": 2, "severity": 3, "message": 4, "code": 5, "loop": true }
  ] },
  { "pattern": { "regexp": "^(\\S.*?):(\\d+):(\\d+): (?:fatal )?(error|warning): (.+)$",
    "file": 1, "line": 2, "column": 3, "severity": 4, "message": 5 } },
  { "pattern": { "regexp": "^(?:vet: )?(\\S.*?\\.go):(\\d+):(\\d+): (.+)$",
    "file": 1, "line": 2, "column": 3, "message": 4 } }
]"#;
