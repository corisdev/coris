//! `lsp_types` to Coris's own types, through a [`Document`] for positions
//! (constitution V: nothing here is public outside the crate).

use std::path::{Path, PathBuf};

use lsp_types::{
    CompletionItemKind, CompletionResponse, CompletionTextEdit, DocumentSymbolResponse,
    GotoDefinitionResponse, HoverContents, InsertTextFormat, MarkedString, NumberOrString, OneOf,
    SymbolKind, Uri, WorkspaceSymbolResponse,
};

use crate::ServerKey;
use crate::completion::{CompletionItem, CompletionList, strip_snippet};
use crate::diagnostics::{Diagnostic, Severity};
use crate::document::Document;
use crate::registry::{HoverBlock, HoverInfo, Location};
use crate::symbols::{Symbol, WorkspaceSymbol, nest};

/// `file://` URI of an absolute path, percent-encoding what must be.
pub(crate) fn path_to_uri(path: &Path) -> Uri {
    let mut text = String::from("file://");
    let raw = path.to_string_lossy().replace('\\', "/");
    if !raw.starts_with('/') {
        text.push('/');
    }
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                text.push(byte as char)
            }
            _ => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text.parse()
        .unwrap_or_else(|_| "file:///".parse().expect("a constant URI"))
}

/// The path of a `file://` URI; `None` for any other scheme.
pub(crate) fn uri_to_path(uri: &Uri) -> Option<PathBuf> {
    let rest = uri.as_str().strip_prefix("file://")?;
    // `file://host/path` is not a local file.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    let text = String::from_utf8(out).ok()?;
    // `file:///C:/x` on Windows.
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if drive.is_ascii_alphabetic() && cfg!(windows) => {
            text[1..].to_owned()
        }
        _ => text,
    };
    Some(PathBuf::from(text))
}

pub(crate) fn severity(s: Option<lsp_types::DiagnosticSeverity>) -> Severity {
    match s {
        Some(lsp_types::DiagnosticSeverity::WARNING) => Severity::Warning,
        Some(lsp_types::DiagnosticSeverity::INFORMATION) => Severity::Information,
        Some(lsp_types::DiagnosticSeverity::HINT) => Severity::Hint,
        _ => Severity::Error,
    }
}

pub(crate) fn diagnostic(
    d: lsp_types::Diagnostic,
    doc: &Document,
    server: &ServerKey,
) -> Diagnostic {
    let range = doc.range(d.range);
    let (line, column) = doc.line_column(range.start);
    Diagnostic {
        range,
        line,
        column,
        severity: severity(d.severity),
        message: d.message,
        source: d.source,
        code: d.code.map(|c| match c {
            NumberOrString::Number(n) => n.to_string(),
            NumberOrString::String(s) => s,
        }),
        server: server.clone(),
    }
}

pub(crate) fn hover(h: lsp_types::Hover, doc: &Document) -> Option<HoverInfo> {
    let marked = |m: MarkedString| match m {
        MarkedString::String(s) => HoverBlock::Markdown(s),
        MarkedString::LanguageString(l) => HoverBlock::Code {
            language: l.language,
            text: l.value,
        },
    };
    let blocks: Vec<HoverBlock> = match h.contents {
        HoverContents::Scalar(m) => vec![marked(m)],
        HoverContents::Array(ms) => ms.into_iter().map(marked).collect(),
        HoverContents::Markup(m) => vec![HoverBlock::Markdown(m.value)],
    }
    .into_iter()
    .filter(|b| match b {
        HoverBlock::Markdown(s) => !s.trim().is_empty(),
        HoverBlock::Code { text, .. } => !text.trim().is_empty(),
    })
    .collect();
    (!blocks.is_empty()).then(|| HoverInfo {
        blocks,
        range: h.range.map(|r| doc.range(r)),
    })
}

/// The `(uri, range)` pairs of a definition answer.
pub(crate) fn definition_targets(response: GotoDefinitionResponse) -> Vec<(Uri, lsp_types::Range)> {
    match response {
        GotoDefinitionResponse::Scalar(l) => vec![(l.uri, l.range)],
        GotoDefinitionResponse::Array(ls) => ls.into_iter().map(|l| (l.uri, l.range)).collect(),
        GotoDefinitionResponse::Link(links) => links
            .into_iter()
            .map(|l| (l.target_uri, l.target_selection_range))
            .collect(),
    }
}

/// Turns server ranges in any file into [`Location`]s, using `doc_of` for
/// the text of each file (the open document, else the file on disk).
pub(crate) fn locations(
    targets: Vec<(Uri, lsp_types::Range)>,
    doc_of: &mut dyn FnMut(&Path) -> Option<Document>,
) -> Vec<Location> {
    let mut out: Vec<Location> = Vec::new();
    for (uri, range) in targets {
        let Some(path) = uri_to_path(&uri) else {
            continue;
        };
        let Some(doc) = doc_of(&path) else { continue };
        let range = doc.range(range);
        let (line, column) = doc.line_column(range.start);
        let location = Location {
            text: doc.line_text(range.start).to_owned(),
            path,
            range,
            line,
            column,
            read_only: false,
        };
        if !out.contains(&location) {
            out.push(location);
        }
    }
    out
}

pub(crate) fn symbol_kind(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::FUNCTION | SymbolKind::METHOD | SymbolKind::CONSTRUCTOR => "fn",
        SymbolKind::STRUCT => "struct",
        SymbolKind::ENUM => "enum",
        SymbolKind::ENUM_MEMBER => "variant",
        SymbolKind::INTERFACE => "trait",
        SymbolKind::MODULE | SymbolKind::NAMESPACE | SymbolKind::PACKAGE => "mod",
        SymbolKind::CONSTANT => "const",
        SymbolKind::FIELD | SymbolKind::PROPERTY => "field",
        SymbolKind::VARIABLE => "let",
        SymbolKind::CLASS => "class",
        SymbolKind::TYPE_PARAMETER => "type",
        SymbolKind::OBJECT => "table",
        SymbolKind::KEY => "key",
        _ => "symbol",
    }
}

pub(crate) fn document_symbols(response: DocumentSymbolResponse, doc: &Document) -> Vec<Symbol> {
    fn nested(s: lsp_types::DocumentSymbol, doc: &Document) -> Symbol {
        Symbol {
            name: s.name,
            kind: symbol_kind(s.kind).into(),
            range: doc.range(s.range),
            selection: doc.range(s.selection_range),
            children: s
                .children
                .unwrap_or_default()
                .into_iter()
                .map(|c| nested(c, doc))
                .collect(),
        }
    }
    match response {
        DocumentSymbolResponse::Nested(list) => list.into_iter().map(|s| nested(s, doc)).collect(),
        DocumentSymbolResponse::Flat(list) => nest(
            list.into_iter()
                .map(|s| {
                    let range = doc.range(s.location.range);
                    Symbol {
                        name: s.name,
                        kind: symbol_kind(s.kind).into(),
                        selection: range.clone(),
                        range,
                        children: Vec::new(),
                    }
                })
                .collect(),
        ),
    }
}

pub(crate) fn workspace_symbols(
    response: WorkspaceSymbolResponse,
    doc_of: &mut dyn FnMut(&Path) -> Option<Document>,
) -> Vec<WorkspaceSymbol> {
    let items: Vec<(String, SymbolKind, Uri, Option<lsp_types::Range>)> = match response {
        WorkspaceSymbolResponse::Flat(list) => list
            .into_iter()
            .map(|s| (s.name, s.kind, s.location.uri, Some(s.location.range)))
            .collect(),
        WorkspaceSymbolResponse::Nested(list) => list
            .into_iter()
            .map(|s| match s.location {
                OneOf::Left(l) => (s.name, s.kind, l.uri, Some(l.range)),
                OneOf::Right(w) => (s.name, s.kind, w.uri, None),
            })
            .collect(),
    };
    items
        .into_iter()
        .filter_map(|(name, kind, uri, range)| {
            let range = range.unwrap_or_default();
            let location = locations(vec![(uri, range)], doc_of).pop()?;
            Some(WorkspaceSymbol {
                name,
                kind: symbol_kind(kind).into(),
                location,
            })
        })
        .collect()
}

fn completion_kind(kind: Option<CompletionItemKind>) -> &'static str {
    match kind {
        Some(CompletionItemKind::FUNCTION | CompletionItemKind::METHOD) => "fn",
        Some(CompletionItemKind::CONSTRUCTOR) => "new",
        Some(CompletionItemKind::FIELD | CompletionItemKind::PROPERTY) => "field",
        Some(CompletionItemKind::VARIABLE) => "let",
        Some(CompletionItemKind::CLASS | CompletionItemKind::STRUCT) => "struct",
        Some(CompletionItemKind::INTERFACE) => "trait",
        Some(CompletionItemKind::MODULE) => "mod",
        Some(CompletionItemKind::ENUM) => "enum",
        Some(CompletionItemKind::ENUM_MEMBER) => "variant",
        Some(CompletionItemKind::KEYWORD) => "kw",
        Some(CompletionItemKind::SNIPPET) => "snip",
        Some(CompletionItemKind::CONSTANT) => "const",
        Some(CompletionItemKind::TYPE_PARAMETER) => "type",
        Some(CompletionItemKind::FILE) => "file",
        Some(CompletionItemKind::FOLDER) => "dir",
        _ => "",
    }
}

pub(crate) fn completions(response: CompletionResponse, doc: &Document) -> CompletionList {
    let (items, incomplete) = match response {
        CompletionResponse::Array(items) => (items, false),
        CompletionResponse::List(list) => (list.items, list.is_incomplete),
    };
    let items = items
        .into_iter()
        .map(|item| {
            let snippet = item.insert_text_format == Some(InsertTextFormat::SNIPPET);
            let (replace, text) = match item.text_edit {
                Some(CompletionTextEdit::Edit(e)) => (Some(doc.range(e.range)), e.new_text),
                Some(CompletionTextEdit::InsertAndReplace(e)) => {
                    (Some(doc.range(e.replace)), e.new_text)
                }
                None => (None, item.insert_text.unwrap_or_else(|| item.label.clone())),
            };
            CompletionItem {
                kind: completion_kind(item.kind).into(),
                detail: item.detail,
                documentation: item.documentation.map(|d| match d {
                    lsp_types::Documentation::String(s) => s,
                    lsp_types::Documentation::MarkupContent(m) => m.value,
                }),
                replace,
                insert: if snippet { strip_snippet(&text) } else { text },
                sort_text: item.sort_text,
                filter_text: item.filter_text,
                label: item.label,
            }
        })
        .collect();
    CompletionList { items, incomplete }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paths_and_uris_round_trip() {
        let path = Path::new("/tmp/a dir/é#1.rs");
        let uri = path_to_uri(path);
        assert_eq!(uri.as_str(), "file:///tmp/a%20dir/%C3%A9%231.rs");
        assert_eq!(uri_to_path(&uri).as_deref(), Some(path));
        let other: Uri = "https://example.com/x".parse().unwrap();
        assert!(uri_to_path(&other).is_none());
    }

    #[test]
    fn converts_diagnostics_hover_and_completions() {
        let doc = Document::new("let é = 1;\nfoo.ba\n".into());
        let server = ServerKey {
            project_root: "/api".into(),
            server: "ra".into(),
        };
        let d: lsp_types::Diagnostic = serde_json::from_value(json!({
            "range": {"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 5}},
            "severity": 2, "message": "unused", "source": "rustc", "code": "E1"
        }))
        .unwrap();
        let d = diagnostic(d, &doc, &server);
        assert_eq!(d.range, 4..6);
        assert_eq!((d.line, d.column, d.severity), (1, 5, Severity::Warning));
        assert_eq!(d.code.as_deref(), Some("E1"));

        let h: lsp_types::Hover = serde_json::from_value(json!({
            "contents": {"kind": "markdown", "value": "```rust\nfn foo()\n```\nDocs"}
        }))
        .unwrap();
        assert_eq!(hover(h, &doc).unwrap().blocks.len(), 1);
        let empty: lsp_types::Hover = serde_json::from_value(json!({"contents": ""})).unwrap();
        assert!(hover(empty, &doc).is_none());

        let c: CompletionResponse = serde_json::from_value(json!({
            "isIncomplete": true,
            "items": [
                {"label": "bar", "kind": 2, "insertTextFormat": 2,
                 "textEdit": {"range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 6}},
                              "newText": "bar(${1:x})$0"}},
                {"label": "baz", "detail": "u32"}
            ]
        }))
        .unwrap();
        let list = completions(c, &doc);
        assert!(list.incomplete);
        assert_eq!(list.items[0].insert, "bar(x)");
        assert_eq!(list.items[0].replace, Some(16..18));
        assert_eq!(list.items[0].kind, "fn");
        assert_eq!(list.items[1].insert, "baz");
        assert_eq!(list.items[1].replace, None);
    }

    #[test]
    fn flat_symbols_are_nested() {
        let doc = Document::new("impl A {\n  fn b() {}\n}\n".into());
        let flat: DocumentSymbolResponse = serde_json::from_value(json!([
            {"name": "b", "kind": 6, "location": {"uri": "file:///a.rs",
              "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 11}}}},
            {"name": "A", "kind": 23, "location": {"uri": "file:///a.rs",
              "range": {"start": {"line": 0, "character": 0}, "end": {"line": 2, "character": 1}}}}
        ]))
        .unwrap();
        let tree = document_symbols(flat, &doc);
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].kind, "struct");
        assert_eq!(tree[0].children[0].name, "b");
        assert_eq!(tree[0].children[0].kind, "fn");
    }
}
