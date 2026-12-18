//! Document and workspace symbols (research R10, data-model.md `Symbol`,
//! `WorkspaceSymbol`).

use std::ops::Range;

use crate::registry::Location;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// Short label: `fn`, `struct`, `mod`…
    pub kind: String,
    /// The whole symbol, in UTF-8 bytes.
    pub range: Range<usize>,
    /// Its name, where the cursor goes.
    pub selection: Range<usize>,
    pub children: Vec<Symbol>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSymbol {
    pub name: String,
    pub kind: String,
    pub location: Location,
}

/// The symbols enclosing `offset`, outermost first (US6).
pub fn symbol_chain(symbols: &[Symbol], offset: usize) -> Vec<&Symbol> {
    let mut chain = Vec::new();
    let mut level = symbols;
    while let Some(symbol) = level
        .iter()
        .find(|s| s.range.start <= offset && offset <= s.range.end)
    {
        chain.push(symbol);
        level = &symbol.children;
    }
    chain
}

/// Nests a flat list by range: each symbol goes under the smallest one
/// that contains it.
pub(crate) fn nest(mut flat: Vec<Symbol>) -> Vec<Symbol> {
    // Outer symbols first: by start, then the longest.
    flat.sort_by(|a, b| {
        (a.range.start, std::cmp::Reverse(a.range.end))
            .cmp(&(b.range.start, std::cmp::Reverse(b.range.end)))
    });
    let mut roots: Vec<Symbol> = Vec::new();
    for symbol in flat {
        insert(&mut roots, symbol);
    }
    roots
}

fn insert(level: &mut Vec<Symbol>, symbol: Symbol) {
    if let Some(parent) = level.iter_mut().rev().find(|p| {
        p.range.start <= symbol.range.start
            && symbol.range.end <= p.range.end
            && p.range != symbol.range
    }) {
        insert(&mut parent.children, symbol);
    } else {
        level.push(symbol);
    }
}

/// Every symbol of a tree, depth first, for the palette.
pub fn flatten(symbols: &[Symbol]) -> Vec<&Symbol> {
    let mut out = Vec::new();
    for s in symbols {
        out.push(s);
        out.extend(flatten(&s.children));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(name: &str, range: Range<usize>) -> Symbol {
        Symbol {
            name: name.into(),
            kind: "fn".into(),
            selection: range.start..range.start + 1,
            range,
            children: Vec::new(),
        }
    }

    #[test]
    fn nests_and_finds_the_chain() {
        let tree = nest(vec![
            sym("refund", 30..60),
            sym("Order", 0..100),
            sym("other", 120..140),
            sym("inner", 40..50),
        ]);
        assert_eq!(tree.len(), 2);
        let names: Vec<_> = symbol_chain(&tree, 45)
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["Order", "refund", "inner"]);
        let names: Vec<_> = symbol_chain(&tree, 10)
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(names, ["Order"]);
        assert!(symbol_chain(&tree, 110).is_empty());
        assert_eq!(flatten(&tree).len(), 4);
    }
}
