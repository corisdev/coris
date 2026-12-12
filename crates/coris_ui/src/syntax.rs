//! Syntax colours and the grammars the editor needs beyond the component
//! library's defaults.
//!
//! The colours follow the One Dark Pro VS Code theme (`themes/OneDark-Pro.json`
//! in Binaryify/OneDark-Pro), mapped from its TextMate scopes onto the
//! tree-sitter capture names the highlighter uses (`one_dark_pro.json`).

use std::sync::Arc;

use gpui_kit::component::highlighter::{GrammarConfig, HighlightTheme, LanguageRegistry};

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

/// The One Dark Pro syntax theme.
pub(crate) fn one_dark_pro() -> Arc<HighlightTheme> {
    let theme: HighlightTheme = serde_json::from_str(include_str!("one_dark_pro.json"))
        .expect("one_dark_pro.json is a valid highlight theme");
    Arc::new(theme)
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

#[cfg(test)]
mod tests {
    use super::*;
    use coris_project::doc::language_for;
    use gpui_kit::base::input::Rope;
    use gpui_kit::component::highlighter::SyntaxHighlighter;
    use gpui_kit::{Hsla, rgb};
    use std::path::Path;

    fn color_of(lang: &str, code: &str, needle: &str) -> Option<Hsla> {
        register_languages();
        let mut highlighter = SyntaxHighlighter::new(lang);
        let rope = Rope::from(code);
        highlighter.update(None, &rope, None);
        let start = code.find(needle).expect("needle in code");
        let theme = one_dark_pro();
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
        let theme = one_dark_pro();
        assert_eq!(theme.name, "One Dark Pro");
        let keyword = theme.style("keyword").and_then(|s| s.color);
        assert_eq!(keyword, hex(0xc678dd));
    }

    #[test]
    fn tsx_highlights_code_and_jsx() {
        let code = "import React from \"react\";\n\
                    export function App(props: Props) {\n  \
                    return <div className=\"app\">{props.title}</div>;\n}\n";
        assert_eq!(color_of("tsx", code, "import"), hex(0xc678dd));
        assert_eq!(color_of("tsx", code, "\"react\""), hex(0x98c379));
        assert_eq!(color_of("tsx", code, "App"), hex(0x61afef));
        assert_eq!(color_of("tsx", code, "Props"), hex(0xe5c07b));
        assert_eq!(color_of("tsx", code, "div"), hex(0xe06c75));
        assert_eq!(color_of("tsx", code, "className"), hex(0xd19a66));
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
