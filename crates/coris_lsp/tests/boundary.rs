//! LSP types stay inside `coris_lsp` (Principle V): the public modules never
//! name `lsp_types`, and the registry's public items never take or return
//! them.

use std::path::Path;

/// Modules exported as `pub mod` (and the fake server's binary).
const PUBLIC: [&str; 13] = [
    "actions.rs",
    "calls.rs",
    "change.rs",
    "completion.rs",
    "defs.rs",
    "diagnostics.rs",
    "install.rs",
    "plan.rs",
    "signature.rs",
    "snippet.rs",
    "symbols.rs",
    "testing.rs",
    "bin/coris-fake-lsp.rs",
];

fn source(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn public_modules_never_name_lsp_types() {
    let offenders: Vec<_> = PUBLIC
        .iter()
        .filter(|name| source(name).contains("lsp_types"))
        .collect();
    assert!(offenders.is_empty(), "lsp_types named in {offenders:?}");
}

#[test]
fn public_registry_items_never_name_lsp_types() {
    // From each `pub` item to the start of its body: the signature or the
    // field.
    let text = source("registry.rs");
    let mut offenders = Vec::new();
    for (start, _) in text.match_indices("pub ") {
        let rest = &text[start..];
        let end = rest.find(['{', ';']).unwrap_or(rest.len());
        let signature = &rest[..end];
        if [
            "lsp_types",
            "ServerCapabilities",
            "GotoDefinitionResponse",
            "CompletionResponse",
            "TextDocumentContentChangeEvent",
        ]
        .iter()
        .any(|t| signature.contains(t))
        {
            offenders.push(signature.lines().next().unwrap_or("").to_owned());
        }
    }
    assert!(
        offenders.is_empty(),
        "public items name LSP types: {offenders:?}"
    );
}
