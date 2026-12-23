//! Colours a tree-sitter query cannot give (`018` FR-027), as VS Code shows
//! them: brackets by how deep they are, and in JavaScript and TypeScript the
//! uses of parameters and constants. Drawn over the colours of `syntax`,
//! through the editor's hook for semantic tokens; no language server is asked.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::Rope;
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::component::input::DocumentRangeSemanticTokensProvider;
use gpui_kit::{App, Task, Window};
use lsp_types::{SemanticToken, SemanticTokenType, SemanticTokens, SemanticTokensLegend};

/// A longer file keeps the query's colours only.
const MAX_LEN: usize = 1024 * 1024;

/// The styles of `one_dark_pro.json` used here. The component's list of names
/// is fixed and has none for these, so three that no grammar uses stand for
/// the second and third bracket (`primary`, `predictive`) and a parameter
/// (`hint`).
const STYLES: [&str; 7] = [
    "constant",
    "primary",
    "predictive",
    "hint",
    "type",
    "variable",
    "function",
];
const BRACKETS: usize = 3;
const PARAMETER: usize = 3;
const CONSTANT: usize = 4;
const VARIABLE: usize = 5;
const FUNCTION: usize = 6;

/// A part of the text and its place in [`STYLES`].
type Token = (Range<usize>, usize);

struct Provider(&'static str);

/// The provider for a file in `language`.
pub(crate) fn provider(language: &'static str) -> Rc<dyn DocumentRangeSemanticTokensProvider> {
    Rc::new(Provider(language))
}

impl DocumentRangeSemanticTokensProvider for Provider {
    fn legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: STYLES.map(SemanticTokenType::new).to_vec(),
            token_modifiers: Vec::new(),
        }
    }

    fn semantic_tokens(
        &self,
        text: &Rope,
        _: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<SemanticTokens>> {
        let (language, text) = (self.0, text.clone());
        cx.background_executor().spawn(async move {
            let data = if text.len() > MAX_LEN {
                Vec::new()
            } else {
                let text = text.to_string();
                encode(&text, &tokens(language, &text))
            };
            Ok(SemanticTokens {
                result_id: None,
                data,
            })
        })
    }
}

/// `tokens`, in order, as the editor takes them: lines, and columns in
/// characters, each from the token before.
fn encode(text: &str, tokens: &[Token]) -> Vec<SemanticToken> {
    let (mut at, mut column) = (0, 0);
    let mut out = Vec::with_capacity(tokens.len());
    let mut last = 0;
    for (range, style) in tokens {
        let between = &text[at..range.start];
        let lines = between.matches('\n').count() as u32;
        match between.rfind('\n') {
            Some(end) => {
                column = between[end + 1..].chars().count() as u32;
                last = 0;
            }
            None => column += between.chars().count() as u32,
        }
        at = range.start;
        out.push(SemanticToken {
            delta_line: lines,
            delta_start: column - last,
            length: text[range.clone()].chars().count() as u32,
            token_type: *style as u32,
            token_modifiers_bitset: 0,
        });
        last = column;
    }
    out
}

/// Whether a node holds names of its own.
fn is_scope(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition"
            | "function_signature"
            | "method_signature"
            | "abstract_method_signature"
            | "call_signature"
            | "construct_signature"
            | "function_type"
            | "constructor_type"
            | "statement_block"
            | "for_statement"
            | "for_in_statement"
            | "catch_clause"
            | "switch_body"
    )
}

/// What to colour in `text`, in order.
fn tokens(language: &str, text: &str) -> Vec<Token> {
    let mut highlighter = SyntaxHighlighter::new(language);
    highlighter.update(None, &Rope::from(text), None);
    let Some(tree) = highlighter.tree() else {
        return Vec::new();
    };
    let names = matches!(language, "javascript" | "typescript" | "tsx");
    let mut out = Vec::new();
    // The open brackets: the closing one, and its place and depth;
    // none for one that is part of a longer token, as `${`.
    let mut open: Vec<(&str, Option<Token>)> = Vec::new();
    let mut depth = 0;
    // Each scope's parent and the style of the names it declares.
    let mut scopes: Vec<(usize, HashMap<&str, usize>)> = vec![(0, HashMap::new())];
    let mut uses: Vec<(usize, Range<usize>)> = Vec::new();
    let mut scope = 0;

    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        let (kind, range) = (node.kind(), node.start_byte()..node.end_byte());
        if !node.is_named() && !range.is_empty() {
            let close = match kind.as_bytes().last() {
                Some(b'(') => Some(")"),
                Some(b'[') => Some("]"),
                Some(b'{') => Some("}"),
                _ => None,
            };
            if let Some(close) = close {
                let coloured = kind.len() == 1;
                open.push((close, coloured.then(|| (range.clone(), depth))));
                depth += usize::from(coloured);
            } else if matches!(kind, ")" | "]" | "}")
                && let Some(at) = open.iter().rposition(|(close, _)| *close == kind)
            {
                // One left open in between has no pair, so no colour.
                for (_, other) in open.drain(at + 1..) {
                    depth -= usize::from(other.is_some());
                }
                if let Some((_, Some((opened, level)))) = open.pop() {
                    depth = level;
                    out.push((opened, level % BRACKETS));
                    out.push((range.clone(), level % BRACKETS));
                }
            }
        }
        if names {
            // Patterns that declare names, in which scope and with what style.
            let mut declared = Vec::new();
            if kind.ends_with("function_declaration")
                && let Some(name) = node.child_by_field_name("name")
            {
                declared.push((name, FUNCTION));
            }
            if matches!(kind, "lexical_declaration" | "variable_declaration") {
                let constant = node.child(0).is_some_and(|word| word.kind() == "const");
                for child in node.named_children(&mut node.walk()) {
                    let Some(name) = child.child_by_field_name("name") else {
                        continue;
                    };
                    let value = child.child_by_field_name("value");
                    let function = value.is_some_and(|v| {
                        matches!(v.kind(), "arrow_function" | "function_expression")
                    });
                    declared.push((
                        name,
                        match (function, constant) {
                            (true, _) => FUNCTION,
                            (_, true) => CONSTANT,
                            _ => VARIABLE,
                        },
                    ));
                }
            }
            if is_scope(kind) {
                for (name, style) in declared.drain(..) {
                    scopes[scope].1.insert(&text[name.byte_range()], style);
                }
                scopes.push((scope, HashMap::new()));
                scope = scopes.len() - 1;
            }
            match kind {
                "formal_parameters" => {
                    for child in node.named_children(&mut node.walk()) {
                        declared.push((child, PARAMETER));
                    }
                }
                "arrow_function" => {
                    let one = node.child_by_field_name("parameter");
                    declared.extend(one.map(|name| (name, PARAMETER)));
                }
                "catch_clause" => {
                    let error = node.child_by_field_name("parameter");
                    declared.extend(error.map(|name| (name, VARIABLE)));
                }
                "for_in_statement" => {
                    if let Some(word) = node.child_by_field_name("kind")
                        && let Some(left) = node.child_by_field_name("left")
                    {
                        let constant = word.kind() == "const";
                        declared.push((left, if constant { CONSTANT } else { VARIABLE }));
                    }
                }
                "identifier"
                | "shorthand_property_identifier"
                | "shorthand_property_identifier_pattern"
                    // What is called keeps the colour of a function.
                    if cursor.field_name() != Some("function") =>
                {
                    uses.push((scope, range.clone()));
                }
                _ => {}
            }
            while let Some((pattern, style)) = declared.pop() {
                let part = match pattern.kind() {
                    "identifier" | "shorthand_property_identifier_pattern" => {
                        scopes[scope].1.insert(&text[pattern.byte_range()], style);
                        None
                    }
                    "required_parameter" | "optional_parameter" => {
                        pattern.child_by_field_name("pattern")
                    }
                    "assignment_pattern" | "object_assignment_pattern" => {
                        pattern.child_by_field_name("left")
                    }
                    "pair_pattern" => pattern.child_by_field_name("value"),
                    "object_pattern" | "array_pattern" | "rest_pattern" => {
                        for child in pattern.named_children(&mut pattern.walk()) {
                            declared.push((child, style));
                        }
                        None
                    }
                    _ => None,
                };
                declared.extend(part.map(|part| (part, style)));
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if names && is_scope(cursor.node().kind()) {
                scope = scopes[scope].0;
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                for (mut scope, range) in uses {
                    let name = &text[range.clone()];
                    let style = loop {
                        let (parent, declared) = &scopes[scope];
                        if let Some(style) = declared.get(name) {
                            break Some(*style);
                        }
                        if scope == 0 {
                            break None;
                        }
                        scope = *parent;
                    };
                    out.extend(style.map(|style| (range, style)));
                }
                out.sort_unstable_by_key(|(range, _)| range.start);
                return out;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::register_languages;

    fn found<'a>(language: &str, text: &'a str) -> Vec<(&'a str, &'static str)> {
        register_languages();
        tokens(language, text)
            .into_iter()
            .map(|(range, style)| (&text[range], STYLES[style]))
            .collect()
    }

    #[test]
    fn brackets_go_through_three_colours_by_depth() {
        let of = |language, text| {
            let all = found(language, text);
            let levels = all.iter().map(|(b, style)| {
                let level = STYLES.iter().position(|s| s == style).unwrap();
                format!("{b}{level}")
            });
            levels.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(
            of("rust", "fn f() { g([(1)], \"(\"); } // )"),
            "(0 )0 {0 (1 [2 (0 )0 ]2 )1 }0"
        );
        // `${` is no bracket, what is inside it is.
        assert_eq!(of("typescript", "f(`(${[1]}`);"), "(0 [1 ]1 )0");
        assert_eq!(of("json", "{\"a\": [{}]}"), "{0 [1 {2 }2 ]1 }0");
        assert!(tokens("text", "()").is_empty());
        assert!(tokens("rust", "").is_empty());
    }

    #[test]
    fn a_name_takes_the_colour_of_what_declares_it() {
        let names = |text| {
            let mut all = found("typescript", text);
            all.retain(|(name, _)| !"()[]{}".contains(name));
            all
        };
        assert_eq!(
            names("function f(id: string, { a, b: [c] }) { const s = id; let n = s + a + c; }"),
            [
                ("f", "function"),
                ("id", "hint"),
                ("a", "hint"),
                ("c", "hint"),
                ("s", "type"),
                ("id", "hint"),
                ("n", "variable"),
                ("s", "type"),
                ("a", "hint"),
                ("c", "hint"),
            ]
        );
        // The inner name wins, only inside its scope; a call stays a call.
        assert_eq!(
            names("const x = 1; xs.map(x => x); x; g(x);"),
            [
                ("x", "type"),
                ("x", "hint"),
                ("x", "hint"),
                ("x", "type"),
                ("x", "type"),
            ]
        );
        assert_eq!(names("const go = () => 1; go(); on(go);").len(), 2);
    }

    #[test]
    fn places_are_lines_and_characters() {
        let text = "é(\n\n  (é)(";
        let at = |n: usize| text.char_indices().filter(|c| c.1 != 'é').nth(n).unwrap().0;
        let tokens = [at(0)..at(0) + 1, at(5)..at(5) + 1, at(6)..at(6) + 1];
        let encoded = encode(text, &tokens.map(|range| (range, 0)));
        let places: Vec<_> = encoded
            .iter()
            .map(|t| (t.delta_line, t.delta_start, t.length))
            .collect();
        assert_eq!(places, [(0, 1, 1), (2, 2, 1), (0, 2, 1)]);
    }
}
