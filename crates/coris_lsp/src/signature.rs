//! What a call takes, for the parameter popover (`specs/075-lsp-code-edits`,
//! research R15, data-model.md).

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signatures {
    /// Never empty.
    pub items: Vec<Signature>,
    /// The one the server takes the call for.
    pub active: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    pub label: String,
    /// Markdown.
    pub docs: Option<String>,
    pub parameters: Vec<Parameter>,
    /// The parameter the cursor is at; `None` past the last.
    pub current: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parameter {
    /// In the label, in bytes.
    pub range: Range<usize>,
    /// Markdown.
    pub docs: Option<String>,
}
