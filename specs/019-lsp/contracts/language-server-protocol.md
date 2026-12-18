# Contract: what Coris speaks to a language server

LSP 3.17 over the server's stdin/stdout, `Content-Length` framing, JSON-RPC 2.0. Only `coris_lsp`
sees these messages (`lsp-types` 0.97, the version `gpui-component` uses).

## Start

- Process: program and arguments from `ServerDef`, working directory = folder, environment = the
  login environment (`coris_terminal::login_environment`, as agents get), no shell. stderr kept in the server's log (View Logs), never sent anywhere.
- `initialize`:
  - `rootUri` and one `workspaceFolders` entry = the folder; `processId` = Coris's pid.
  - `general.positionEncodings: ["utf-16"]` (as Zed and Athas); Coris converts its byte offsets.
  - `textDocument.synchronization` (didSave), `publishDiagnostics` (relatedInformation false),
    `hover` (markdown, plaintext), `definition` (linkSupport), `references`,
    `documentSymbol` (hierarchical), `completion` (`snippetSupport: false`,
    `documentationFormat: markdown`), `workspace.symbol`, `window.workDoneProgress: true`,
    `workspace.didChangeWatchedFiles` (dynamicRegistration false).
  - No `initializationOptions` (later, per server, if needed).
- `initialized`, then `didOpen` for every open document the server serves. Messages sent while
`initialize` is pending wait in a queue and go out, serialized for the server's capabilities, once
it answers (Athas `Gate`).

## Documents

`didOpen` (languageId from the server definition: `rust`, `toml`, or the declared name), `didChange`
(incremental when `TextDocumentSyncKind::INCREMENTAL`, else full), `didSave`, `didClose`;
`workspace/didChangeWatchedFiles` for files changed, created or deleted on disk that are not open.

## Requests from Coris

| Request | Used for | Timeout |
|---|---|---|
| `textDocument/hover` | US4 | 10 s |
| `textDocument/definition` | US5 s1–s3 | 10 s |
| `textDocument/references` (`includeDeclaration: true`) | US5 s4 | 10 s |
| `textDocument/completion` | US8 | none shown (dropped when stale) |
| `textDocument/documentSymbol` | US6, US10 s1 | none shown |
| `workspace/symbol` | US10 s2 | 10 s |
| `shutdown`, then `exit` | stop | kill after 2 s |

A request whose document version changed before the answer arrives is answered with nothing to the
UI and `$/cancelRequest` is sent.

## Messages from the server

- `textDocument/publishDiagnostics` → `LspEvent::Diagnostics`.
- `$/progress` with `window/workDoneProgress/create` accepted → progress text in `ServerState`.
- `window/logMessage`, `window/showMessage` → the server's log.
- `workspace/configuration` → `null` for every item; `client/registerCapability` → accepted and
  ignored; `workspace/applyEdit` → refused (`applied: false`); `window/showDocument` → refused.
- `publishDiagnostics` for a file outside the folder is ignored (Edge Cases); definitions and references outside it are kept and open read only (US5 s6).
