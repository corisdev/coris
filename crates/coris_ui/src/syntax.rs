//! Syntax colours and the grammars the editor needs beyond the component
//! library's defaults.
//!
//! The colours follow the One Dark Pro Mix VS Code theme with its `vivid` and
//! `bold` settings on (Binaryify/OneDark-Pro), mapped from its TextMate scopes
//! onto the tree-sitter capture names the highlighter uses
//! (`one_dark_pro.json`). `syntax_tokens` adds what a query cannot tell.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use coris_project::doc::language_for;
use coris_settings::AppearanceSettings;
use gpui_kit::base::input::Rope;
use gpui_kit::component::highlighter::{
    GrammarConfig, HighlightTheme, LanguageRegistry, SyntaxHighlighter,
};

use crate::{theme, themes};

/// JSX tags and attributes, which the stock TSX grammar config leaves out.
/// Listed before the TypeScript query so a tag is not coloured as a variable.
const JSX_HIGHLIGHTS: &str = r#"
(jsx_opening_element name: (_) @tag)
(jsx_closing_element name: (_) @tag)
(jsx_self_closing_element name: (_) @tag)
(jsx_attribute (property_identifier) @attribute)
(jsx_opening_element ["<" ">"] @punctuation.bracket)
(jsx_closing_element ["</" ">"] @punctuation.bracket)
(jsx_self_closing_element ["<" "/>"] @punctuation.bracket)
(jsx_expression ["{" "}"] @punctuation.special)
"#;

/// What VS Code colours otherwise than the stock JavaScript and TypeScript
/// queries. Of two patterns for one node the first wins, so these go in
/// front. `hint` is the style of a parameter, see `syntax_tokens`.
const SCRIPT_HIGHLIGHTS: &str = r#"
(program) @embedded

(import_specifier (identifier) @variable)
(import_clause (identifier) @variable)
(namespace_import (identifier) @variable)

(decorator "@" @punctuation.delimiter)
(decorator (identifier) @function)
(decorator (call_expression function: (identifier) @function))

((method_definition name: (property_identifier) @keyword)
 (#eq? @keyword "constructor"))

(new_expression constructor: (identifier) @type)

((member_expression
  object: (identifier) @type
  property: (property_identifier) @variant)
 (#match? @type "^[A-Z]")
 (#match? @variant "^[A-Z][A-Z0-9_]+$"))
(member_expression object: (identifier) @type)

(call_expression function: (identifier) @function)
((identifier) @type (#match? @type "^_*[A-Z]"))
((identifier) @variable.special
 (#match? @variable.special "^(arguments|module|console|window|document|process)$"))

(this) @variable.special
(super) @variable.special
(regex) @string.regex
(regex "/" @string.regex)
(escape_sequence) @string.escape

"=>" @keyword
(ternary_expression ["?" ":"] @keyword)
"#;

/// The part that needs the TypeScript grammar.
const TYPED_HIGHLIGHTS: &str = r#"
(required_parameter pattern: (identifier) @hint)
(optional_parameter pattern: (identifier) @hint)
(class_heritage (extends_clause value: (identifier) @type))
(union_type "|" @punctuation.delimiter)
(intersection_type "&" @punctuation.delimiter)
"#;

/// The names the stock Rust query leaves plain, modules in a path among
/// them; last, so any other wins.
const RUST_HIGHLIGHTS: &str = r#"
(source_file) @embedded
(scoped_identifier path: (identifier) @type)
(scoped_identifier path: (scoped_identifier name: (identifier) @type))
(scoped_use_list path: (identifier) @type)
(scoped_use_list path: (scoped_identifier name: (identifier) @type))
(identifier) @variable
"#;

/// The red, green, purple and cyan of `one_dark_pro.json`, and what they are
/// without `appearance.vivid`.
const VIVID: [(&str, &str); 4] = [
    ("#ef596f", "#e06c75"),
    ("#89ca78", "#98c379"),
    ("#d55fde", "#c678dd"),
    ("#2bbac5", "#56b6c2"),
];

/// The styles `syntax_tokens` gives the three levels of brackets, whose
/// colours the extension fixes: `vivid` does not change them.
const BRACKETS: [&str; 3] = ["enum", "primary", "predictive"];

/// How code looks with `appearance` (`016`): the token colours are the same
/// in every theme, as in VS Code, but for comments, which must read on its
/// background; the editor's own are the theme's.
pub(crate) fn highlight_theme(appearance: &AppearanceSettings) -> Arc<HighlightTheme> {
    let mut theme: serde_json::Value = serde_json::from_str(include_str!("one_dark_pro.json"))
        .expect("one_dark_pro.json is valid JSON");
    let style = &mut theme["style"];
    let hex = |c: u32| serde_json::Value::from(format!("#{c:06x}"));
    style["editor.background"] = hex(themes::shown(theme::BACKGROUND));
    style["editor.foreground"] = hex(themes::shown(theme::FOREGROUND));
    style["editor.active_line.background"] = hex(themes::current().active_line);
    style["editor.line_number"] = hex(themes::shown(theme::LINE_NUMBER));
    style["editor.active_line_number"] = hex(themes::shown(theme::FOREGROUND));
    for name in ["comment", "comment.doc"] {
        style["syntax"][name]["color"] = hex(themes::shown(theme::COMMENT));
    }
    for (name, token) in style["syntax"].as_object_mut().into_iter().flatten() {
        if BRACKETS.contains(&name.as_str()) {
            continue;
        }
        if !appearance.vivid
            && let Some((_, classic)) = VIVID.iter().find(|(vivid, _)| token["color"] == *vivid)
        {
            token["color"] = (*classic).into();
        }
        let Some(token) = token.as_object_mut() else {
            continue;
        };
        if !appearance.bold {
            token.remove("font_weight");
        }
        if !appearance.italic && token.get("font_style").is_some_and(|s| s == "italic") {
            token.remove("font_style");
        }
    }
    Arc::new(serde_json::from_value(theme).expect("one_dark_pro.json is a valid highlight theme"))
}

/// Registers grammars whose default config highlights too little.
///
/// The component library highlights `.tsx` with only the TypeScript-specific
/// part of the upstream query, so strings, keywords and functions stay plain.
/// The TSX grammar is a superset of TypeScript, so the full TypeScript query
/// applies, with the JSX patterns in front.
pub(crate) fn register_languages() {
    let registry = LanguageRegistry::singleton();
    let (Some(tsx), Some(ts)) = (registry.language("tsx"), registry.language("typescript")) else {
        return;
    };
    let Some(language) = tsx.language else {
        return;
    };
    for (name, before, after) in [
        (
            "javascript",
            format!("(class_heritage (identifier) @type)\n{SCRIPT_HIGHLIGHTS}"),
            "",
        ),
        (
            "typescript",
            format!("{TYPED_HIGHLIGHTS}\n{SCRIPT_HIGHLIGHTS}"),
            "",
        ),
        ("rust", String::new(), RUST_HIGHLIGHTS),
    ] {
        if let Some(mut config) = registry.language(name)
            // Registered before, by a test in the same process.
            && !(config.highlights.contains(&before) && config.highlights.contains(after))
        {
            // They only take the colour from a parameter: the component gives
            // `local.definition` no style.
            config.locals = "".into();
            config.highlights = format!("{before}\n{}\n{after}", config.highlights).into();
            registry.register(name, &config);
        }
    }
    let ts = registry.language("typescript").unwrap_or(ts);
    let highlights = format!("{JSX_HIGHLIGHTS}\n{}", ts.highlights);
    let config = GrammarConfig::new(
        "tsx",
        language,
        ts.injection_languages.clone(),
        &highlights,
        &ts.injections,
        &ts.locals,
    );
    registry.register("tsx", &config);
}

/// The strings and comments of `text`, in order (`068` R5). Code inside a
/// string, as in a template, is not part of it. None without a grammar.
pub(crate) fn strings_and_comments(path: &Path, text: &str) -> Vec<Range<usize>> {
    let mut highlighter = SyntaxHighlighter::new(language_for(path));
    highlighter.update(None, &Rope::from(text), None);
    let Some(tree) = highlighter.tree() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    // What the walk is inside of, by depth: a string, from where its next
    // part starts, or code inside one.
    let mut inside: Vec<(usize, Option<usize>)> = Vec::new();
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        let node = cursor.node();
        let (kind, range) = (node.kind(), node.start_byte()..node.end_byte());
        let mut children = true;
        if let Some((_, Some(from))) = inside.last().copied() {
            if ["interpolation", "substitution", "expansion"]
                .iter()
                .any(|code| kind.contains(code))
            {
                out.push(from..range.start);
                inside.push((depth, None));
            }
        } else if kind.contains("comment") {
            out.push(range);
            children = false;
        } else if node.is_named()
            && ["string", "quote_scalar", "char_literal", "rune_literal"]
                .iter()
                .any(|string| kind.contains(string))
        {
            inside.push((depth, Some(range.start)));
        }
        if children && cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        loop {
            // Leaving the node.
            if inside.last().is_some_and(|(at, _)| *at == depth) {
                let end = cursor.node().end_byte();
                match (inside.pop(), inside.last_mut()) {
                    (Some((_, Some(from))), _) => out.push(from..end),
                    (_, Some((_, from))) => *from = Some(end),
                    _ => {}
                }
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                out.retain(|r| !r.is_empty());
                return out;
            }
            depth -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Hsla, rgb};

    fn parts<'a>(name: &str, text: &'a str) -> Vec<&'a str> {
        register_languages();
        let ranges = strings_and_comments(Path::new(name), text);
        ranges.into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn strings_and_comments_are_found_and_code_inside_them_is_not() {
        assert_eq!(
            parts("a.rs", "// é (\nlet a = \"(\"; /* [ */ f('{', r#\"}\"#);\n"),
            ["// é (", "\"(\"", "/* [ */", "'{'", "r#\"}\"#"]
        );
        assert_eq!(
            parts("a.ts", "a(`x ${ f(\")\") } y`);"),
            ["`x ", "\")\"", " y`"]
        );
        assert_eq!(parts("a.py", "f'{a}' # (\n"), ["f'", "'", "# ("]);
        assert!(parts("a.txt", "\"(\" // x").is_empty());
        assert!(parts("a.rs", "").is_empty());
    }

    fn color_of(lang: &str, code: &str, needle: &str) -> Option<Hsla> {
        register_languages();
        let mut highlighter = SyntaxHighlighter::new(lang);
        let rope = Rope::from(code);
        highlighter.update(None, &rope, None);
        let start = code.find(needle).expect("needle in code");
        let theme = highlight_theme(&AppearanceSettings::default());
        highlighter
            .styles(&(start..start + needle.len()), theme.as_ref())
            .into_iter()
            .find(|(range, _)| range.start <= start && start < range.end)
            .and_then(|(_, style)| style.color)
    }

    fn hex(value: u32) -> Option<Hsla> {
        Some(rgb(value).into())
    }

    #[test]
    fn theme_parses_with_one_dark_pro_colours() {
        let theme = highlight_theme(&AppearanceSettings::default());
        assert_eq!(theme.name, "One Dark Pro");
        let keyword = theme.style("keyword").and_then(|s| s.color);
        assert_eq!(keyword, hex(0xd55fde));
    }

    #[test]
    fn tsx_highlights_code_and_jsx() {
        let code = "import React from \"react\";\n\
                    export function App(props: Props) {\n  \
                    return <div className=\"app\">{props.title}</div>;\n}\n";
        assert_eq!(color_of("tsx", code, "import"), hex(0xd55fde));
        assert_eq!(color_of("tsx", code, "\"react\""), hex(0x89ca78));
        assert_eq!(color_of("tsx", code, "App"), hex(0x61afef));
        assert_eq!(color_of("tsx", code, "Props"), hex(0xe5c07b));
        assert_eq!(color_of("tsx", code, "div"), hex(0xef596f));
        assert_eq!(color_of("tsx", code, "className"), hex(0xd19a66));
    }

    /// The example of a NestJS controller, coloured as VS Code does.
    #[test]
    fn typescript_is_coloured_as_in_vs_code() {
        const RED: u32 = 0xef596f;
        const YELLOW: u32 = 0xe5c07b;
        const BLUE: u32 = 0x61afef;
        const PURPLE: u32 = 0xd55fde;
        const CYAN: u32 = 0x2bbac5;
        const GREY: u32 = 0xabb2bf;
        let code = "import {Imported, TOKEN} from './x';\n\
                    @Controller('s')\n\
                    export class Sessions {\n  \
                    constructor(private readonly service: Service) {}\n  \
                    @Api({status: Space.EXTERNAL_ONE, kind: [Dto], other: OTHER_TOKEN})\n  \
                    async detail(id: string): Promise<Doc> {\n    \
                    return this.field.load(new Thing(a ? /r/ : 1), (z) => z);\n  }\n}\n";
        for language in ["typescript", "tsx"] {
            for (part, expected) in [
                ("Imported", RED),
                ("TOKEN", RED),
                ("@Con", GREY),
                ("Controller", BLUE),
                ("Sessions", YELLOW),
                ("constructor", PURPLE),
                ("readonly", PURPLE),
                ("service", RED),
                (": Service", GREY),
                ("Service", YELLOW),
                ("Api", BLUE),
                ("status", RED),
                ("Space", YELLOW),
                ("EXTERNAL_ONE", CYAN),
                ("Dto", YELLOW),
                ("OTHER_TOKEN", YELLOW),
                ("detail", BLUE),
                ("string", YELLOW),
                ("Promise", YELLOW),
                ("this", YELLOW),
                ("field", RED),
                ("load", BLUE),
                ("Thing", YELLOW),
                ("? /", PURPLE),
                ("/r/", RED),
                ("=>", PURPLE),
            ] {
                let color = color_of(language, code, part);
                assert_eq!(color, hex(expected), "{part} in {language}");
            }
        }
        let js = "const a = new Foo(b.c, X.ONE);";
        assert_eq!(color_of("javascript", js, "Foo"), hex(YELLOW));
        assert_eq!(color_of("javascript", js, "ONE"), hex(CYAN));
        let rust = "fn f(a: u8) { let b = g(a, Foo::new()); }";
        assert_eq!(color_of("rust", rust, "b ="), hex(RED));
        assert_eq!(color_of("rust", rust, "g("), hex(BLUE));
        assert_eq!(color_of("rust", rust, "Foo"), hex(YELLOW));
        let path = "use std::ops::{a, B};";
        assert_eq!(color_of("rust", path, "std"), hex(YELLOW));
        assert_eq!(color_of("rust", path, "ops"), hex(YELLOW));
        assert_eq!(color_of("rust", path, "a,"), hex(RED));
    }

    #[test]
    fn every_mapped_extension_has_a_working_grammar() {
        register_languages();
        for ext in [
            "rs", "toml", "md", "json", "yml", "sh", "py", "js", "ts", "tsx", "html", "css", "go",
            "c", "cpp",
        ] {
            let lang = language_for(Path::new(&format!("file.{ext}")));
            let mut highlighter = SyntaxHighlighter::new(lang);
            highlighter.update(None, &Rope::from("x"), None);
            assert!(
                highlighter.tree().is_some(),
                "{ext} ({lang}) does not parse"
            );
        }
    }
}
