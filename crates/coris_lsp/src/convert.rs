//! `lsp_types` to Coris's own types, through a [`Document`] for positions
//! (constitution V: nothing here is public outside the crate).

use std::path::{Path, PathBuf};

use lsp_types::{
    CodeActionOrCommand, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    DocumentChangeOperation, DocumentChanges, DocumentSymbolResponse, GotoDefinitionResponse,
    HoverContents, InsertTextFormat, MarkedString, NumberOrString, OneOf, ParameterLabel,
    PrepareRenameResponse, SymbolKind, TextDocumentEdit, TextEdit, Uri, WorkspaceEdit,
    WorkspaceSymbolResponse,
};

use crate::ServerKey;
use crate::actions::{Action, Group};
use crate::calls::Call;
use crate::change::{Change, FileEdits, Raw, Refused, Seen, Snapshot};
use crate::completion::{CompletionItem, CompletionList, Resolved};
use crate::diagnostics::{Diagnostic, Severity};
use crate::document::{Document, Edit};
use crate::registry::{Docs, HoverBlock, HoverInfo, Location};
use crate::signature::{Parameter, Signature, Signatures};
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
    let raw = Raw(serde_json::to_value(&d).unwrap_or_default());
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
        server: Some(server.clone()),
        raw,
    }
}

/// Edits in bytes of `doc`, in text order; `None` when some overlap.
pub(crate) fn text_edits(edits: Vec<TextEdit>, doc: &Document) -> Option<Vec<Edit>> {
    let mut edits: Vec<Edit> = edits
        .into_iter()
        .map(|e| Edit {
            range: doc.range(e.range),
            text: e.new_text,
        })
        .collect();
    // Stable: several insertions at one place keep the server's order.
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    let apart = edits.windows(2).all(|w| w[0].range.end <= w[1].range.start);
    apart.then_some(edits)
}

/// A server's `WorkspaceEdit`, for the texts as they were `asked` about
/// (`075` R1).
pub(crate) fn workspace_edit(
    edit: serde_json::Value,
    asked: &Snapshot,
    docs: &Docs,
) -> Result<Change, Refused> {
    let edit: WorkspaceEdit = serde_json::from_value(edit).map_err(|_| Refused::Invalid)?;
    let mut by_file: std::collections::BTreeMap<PathBuf, Vec<TextEdit>> = Default::default();
    let mut add = |uri: &Uri, version: Option<i32>, edits: Vec<TextEdit>| {
        let path = uri_to_path(uri).ok_or(Refused::Invalid)?;
        if let (Some(version), Some(known)) = (version, asked.versions.get(&path))
            && version != *known
        {
            return Err(Refused::Stale(path));
        }
        by_file.entry(path).or_default().extend(edits);
        Ok(())
    };
    let mut document = |d: TextDocumentEdit| {
        let edits = d.edits.into_iter();
        let edits = edits.map(|e| match e {
            OneOf::Left(edit) => edit,
            OneOf::Right(annotated) => annotated.text_edit,
        });
        add(
            &d.text_document.uri,
            d.text_document.version,
            edits.collect(),
        )
    };
    match (edit.document_changes, edit.changes) {
        (Some(DocumentChanges::Edits(list)), _) => list.into_iter().try_for_each(&mut document)?,
        (Some(DocumentChanges::Operations(list)), _) => {
            for operation in list {
                match operation {
                    DocumentChangeOperation::Op(_) => return Err(Refused::FilesMoved),
                    DocumentChangeOperation::Edit(edit) => document(edit)?,
                }
            }
        }
        (None, Some(changes)) => {
            for (uri, edits) in changes {
                add(&uri, None, edits)?;
            }
        }
        (None, None) => {}
    }
    let mut files = Vec::new();
    for (path, edits) in by_file.into_iter().filter(|(_, edits)| !edits.is_empty()) {
        files.push(file_edits(path, edits, asked, docs)?);
    }
    Ok(Change { files })
}

fn file_edits(
    path: PathBuf,
    edits: Vec<TextEdit>,
    asked: &Snapshot,
    docs: &Docs,
) -> Result<FileEdits, Refused> {
    let open = crate::registry::open_doc(docs, &path);
    let (doc, seen, shift) = match (open, asked.versions.get(&path)) {
        (Some(doc), Some(version)) if doc.version() == *version => {
            let version = *version;
            (doc, Seen::Open { version }, 0)
        }
        // Opened, closed or edited since.
        (Some(_), _) | (None, Some(_)) => return Err(Refused::Stale(path)),
        (None, None) => {
            let Ok(meta) = std::fs::metadata(&path) else {
                return Err(Refused::Unreadable(path));
            };
            let modified = meta.modified().ok();
            if modified.is_none_or(|m| m >= asked.at) {
                return Err(Refused::Stale(path));
            }
            let Some(text) = crate::server::read_small(&path) else {
                return Err(Refused::Unreadable(path));
            };
            let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let shift = text.len() - body.len();
            // An insertion at the very start is the same place either way.
            let unsure =
                |r: &lsp_types::Range| r.start.line == 0 && (r.end.line, r.end.character) != (0, 0);
            if shift > 0 && edits.iter().any(|e| unsure(&e.range)) {
                return Err(Refused::Marked(path));
            }
            let seen = Seen::Disk {
                modified,
                len: meta.len(),
            };
            (Document::new(body.to_owned()), seen, shift)
        }
    };
    let mut edits = text_edits(edits, &doc).ok_or(Refused::Invalid)?;
    for edit in &mut edits {
        edit.range = edit.range.start + shift..edit.range.end + shift;
    }
    Ok(FileEdits { path, edits, seen })
}

/// The entries of a `textDocument/codeAction` answer.
pub(crate) fn code_actions(
    value: serde_json::Value,
    server: &ServerKey,
    asked: &std::sync::Arc<Snapshot>,
) -> Vec<Action> {
    let serde_json::Value::Array(items) = value else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|raw| {
            let item = serde_json::from_value::<CodeActionOrCommand>(raw.clone()).ok()?;
            let (title, group, preferred, disabled) = match item {
                CodeActionOrCommand::Command(c) => (c.title, Group::More, false, None),
                CodeActionOrCommand::CodeAction(a) => (
                    a.title,
                    Group::of(a.kind.as_ref().map(|k| k.as_str())),
                    a.is_preferred == Some(true),
                    a.disabled.map(|d| d.reason),
                ),
            };
            Some(Action {
                title: title.lines().collect::<Vec<_>>().join(" "),
                group,
                preferred,
                disabled,
                server: server.clone(),
                raw: Raw(raw),
                asked: asked.clone(),
            })
        })
        .collect()
}

/// The word around `offset`: letters, digits and `_`.
fn word_at(text: &str, offset: usize) -> Option<std::ops::Range<usize>> {
    let is_word = |c: &char| c.is_alphanumeric() || *c == '_';
    let (before, after) = text.split_at_checked(offset)?;
    let len = |chars: &mut dyn Iterator<Item = char>| -> usize {
        chars.take_while(is_word).map(char::len_utf8).sum()
    };
    let word = offset - len(&mut before.chars().rev())..offset + len(&mut after.chars());
    (!word.is_empty()).then_some(word)
}

/// What a rename at `offset` renames, from the server's answer or, without
/// one, the word there.
pub(crate) fn renamed(
    answer: Option<serde_json::Value>,
    doc: &Document,
    offset: usize,
) -> Option<(std::ops::Range<usize>, String)> {
    let word = || {
        let word = word_at(doc.text(), offset)?;
        Some((word.clone(), doc.text()[word].to_owned()))
    };
    match answer {
        None => word(),
        Some(value) => match serde_json::from_value::<PrepareRenameResponse>(value).ok()? {
            PrepareRenameResponse::Range(range) => {
                let range = doc.range(range);
                Some((range.clone(), doc.text()[range].to_owned()))
            }
            PrepareRenameResponse::RangeWithPlaceholder { range, placeholder } => {
                Some((doc.range(range), placeholder))
            }
            PrepareRenameResponse::DefaultBehavior { default_behavior } => {
                word().filter(|_| default_behavior)
            }
        },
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

/// A function a server names in a call hierarchy, which calls or is called
/// at `ranges` of `caller`, or of its own file. `None` for one whose file
/// cannot be read.
pub(crate) fn call(
    item: serde_json::Value,
    ranges: Vec<lsp_types::Range>,
    caller: Option<&Uri>,
    server: &ServerKey,
    doc_of: &mut dyn FnMut(&Path) -> Option<Document>,
) -> Option<Call> {
    let parsed: lsp_types::CallHierarchyItem = serde_json::from_value(item.clone()).ok()?;
    let at = locations(vec![(parsed.uri.clone(), parsed.selection_range)], doc_of);
    let uri = caller.unwrap_or(&parsed.uri);
    let places = ranges.into_iter().map(|r| (uri.clone(), r)).collect();
    Some(Call {
        name: parsed.name,
        at: at.into_iter().next()?,
        places: locations(places, doc_of),
        server: server.clone(),
        raw: Raw(item),
    })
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

/// `None` when there is no call at the cursor.
pub(crate) fn signatures(help: lsp_types::SignatureHelp) -> Option<Signatures> {
    let at = help.active_parameter;
    let items = help.signatures.into_iter().map(|s| {
        let mut from = 0;
        let parameters = s.parameters.unwrap_or_default().into_iter().map(|p| {
            let range = match p.label {
                ParameterLabel::Simple(name) => {
                    // The next place of that name after the ones before.
                    let start = s.label[from..].find(&name).map(|at| from + at);
                    start.map_or(0..0, |start| start..start + name.len())
                }
                ParameterLabel::LabelOffsets([start, end]) => {
                    let start = utf8(&s.label, start);
                    start..utf8(&s.label, end).max(start)
                }
            };
            from = from.max(range.end);
            Parameter {
                range,
                docs: p.documentation.map(markdown),
            }
        });
        let parameters: Vec<_> = parameters.collect();
        let current = s.active_parameter.or(at).unwrap_or(0) as usize;
        Signature {
            current: (current < parameters.len()).then_some(current),
            parameters,
            docs: s.documentation.map(markdown),
            label: s.label,
        }
    });
    let items: Vec<_> = items.collect();
    let active = help.active_signature.unwrap_or(0) as usize;
    let active = active.min(items.len().checked_sub(1)?);
    Some(Signatures { items, active })
}

/// The byte where the UTF-16 unit `at` of `text` is.
fn utf8(text: &str, at: u32) -> usize {
    let mut units = 0;
    let found = text.char_indices().find(|(_, c)| {
        let here = units >= at as usize;
        units += c.len_utf16();
        here
    });
    found.map_or(text.len(), |(ix, _)| ix)
}

fn markdown(docs: lsp_types::Documentation) -> String {
    match docs {
        lsp_types::Documentation::String(s) => s,
        lsp_types::Documentation::MarkupContent(m) => m.value,
    }
}

/// What to say beside an item: the import alone, as rust-analyzer writes it,
/// else all there is.
fn origin(details: lsp_types::CompletionItemLabelDetails) -> Option<String> {
    let import = details.detail.as_deref().map(str::trim);
    let import = import.and_then(|d| d.strip_prefix('(')?.strip_suffix(')'));
    if let Some(import) = import.filter(|d| d.starts_with("use ")) {
        return Some(import.to_owned());
    }
    let parts = [details.detail, details.description];
    let parts = parts.iter().flatten().map(|p| p.trim());
    let parts: Vec<&str> = parts.filter(|p| !p.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// The edits are for the text of `doc`.
pub(crate) fn resolved(item: lsp_types::CompletionItem, doc: &Document) -> Resolved {
    let edits = item.additional_text_edits.unwrap_or_default();
    let mut extra: Vec<Edit> = edits
        .into_iter()
        .map(|e| Edit {
            range: doc.range(e.range),
            text: e.new_text.replace("\r\n", "\n"),
        })
        .collect();
    extra.sort_by_key(|e| e.range.start);
    Resolved {
        docs: item.documentation.map(markdown),
        detail: item.detail,
        extra,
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
            let raw = Raw(serde_json::to_value(&item).unwrap_or_default());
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
                from: item.label_details.and_then(origin),
                detail: item.detail,
                documentation: item.documentation.map(markdown),
                replace,
                insert: text,
                snippet,
                raw,
                sort_text: item.sort_text,
                filter_text: item.filter_text,
                label: item.label,
            }
        })
        .collect();
    CompletionList {
        items,
        incomplete,
        server: String::new(),
    }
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
                {"label": "baz", "detail": "u32"},
                {"label": "Map", "labelDetails": {"detail": " (use std::Map)", "description": "Map"}},
                {"label": "get", "labelDetails": {"detail": "(id)", "description": "api"}}
            ]
        }))
        .unwrap();
        let list = completions(c, &doc);
        assert!(list.incomplete);
        assert_eq!(list.items[0].insert, "bar(${1:x})$0");
        assert!(list.items[0].snippet && !list.items[1].snippet);
        let from: Vec<_> = list.items.iter().map(|i| i.from.as_deref()).collect();
        assert_eq!(from, [None, None, Some("use std::Map"), Some("(id) api")]);
        assert_eq!(list.items[0].replace, Some(16..18));
        assert_eq!(list.items[0].kind, "fn");
        assert_eq!(list.items[1].insert, "baz");
        assert_eq!(list.items[1].replace, None);
    }

    #[test]
    fn signatures_point_into_their_labels() {
        let help = |value| signatures(serde_json::from_value(value).unwrap());
        let found = help(json!({
            "signatures": [
                { "label": "fn f(é𝄞: a, a: b)", "documentation": "Docs",
                  "parameters": [{ "label": [5, 11] },
                                 { "label": [13, 17], "documentation": "In cents." }] },
                { "label": "f(a: a, a)", "activeParameter": 1,
                  "parameters": [{ "label": "a: a" }, { "label": "a" }, { "label": "x" }] }
            ],
            "activeSignature": 7, "activeParameter": 3
        }))
        .unwrap();
        assert_eq!(found.active, 1, "never past the last");
        let texts = |ix: usize| {
            let s: &Signature = &found.items[ix];
            let parts = s.parameters.iter().map(|p| &s.label[p.range.clone()]);
            parts.collect::<Vec<_>>()
        };
        assert_eq!(texts(0), ["é𝄞: a", "a: b"]);
        assert_eq!(found.items[1].parameters[1].range, 8..9);
        assert_eq!(texts(1), ["a: a", "a", ""], "one the label does not have");
        assert_eq!(found.items[0].current, None, "past the last");
        assert_eq!(found.items[1].current, Some(1));
        assert_eq!(found.items[0].docs.as_deref(), Some("Docs"));
        assert_eq!(
            found.items[0].parameters[1].docs.as_deref(),
            Some("In cents.")
        );
        let plain =
            json!({ "signatures": [{ "label": "f(a)", "parameters": [{ "label": "a" }] }] });
        assert_eq!(help(plain).unwrap().items[0].current, Some(0));
        assert_eq!(help(json!({ "signatures": [] })), None);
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
