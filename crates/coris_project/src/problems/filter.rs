//! The filter field of the PROBLEMS panel (`019` US3.10): items between
//! commas, each a text, a glob of paths (it has a `*`), or either after a
//! `!`, which hides what it finds.

use std::path::{Component, Path, PathBuf};

use crate::search::{FolderFilter, PathFilter, split};

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// A problem that any of these finds is shown; all are when empty.
    show: Vec<Item>,
    hide: Vec<Item>,
}

#[derive(Debug, Clone)]
struct Item {
    /// In lower case.
    text: String,
    paths: Option<FolderFilter>,
}

impl Item {
    fn new(text: &str, glob: bool) -> Self {
        // A glob that is not finished yet is only a text.
        let paths = (glob
            .then(|| PathFilter::parse(text, "", &[]).ok())
            .flatten())
        .and_then(|filter| filter.folder(""));
        Self {
            text: text.to_lowercase(),
            paths,
        }
    }

    fn finds(&self, path: &Path, texts: &[String]) -> bool {
        self.paths.as_ref().is_some_and(|p| p.searches(path))
            || texts.iter().any(|t| t.contains(&self.text))
    }
}

impl Filter {
    pub fn parse(field: &str) -> Self {
        let mut filter = Self::default();
        for item in split(field) {
            match item.strip_prefix('!').map(str::trim) {
                Some("") => {}
                Some(item) => filter.hide.push(Item::new(item, true)),
                None => filter.show.push(Item::new(item, item.contains('*'))),
            }
        }
        filter
    }

    /// Whether to show a problem of the file `path`, relative to its folder
    /// when it is inside, that says `texts`: its message, source and code.
    pub fn shows(&self, path: &Path, texts: &[&str]) -> bool {
        if self.show.is_empty() && self.hide.is_empty() {
            return true;
        }
        // The globs take no root, which the file of a dependency has.
        let normal = |c: &Component| matches!(c, Component::Normal(_));
        let path: PathBuf = path.components().filter(normal).collect();
        let names: Vec<_> = path.iter().map(|n| n.to_string_lossy()).collect();
        let mut texts: Vec<String> = texts.iter().map(|t| t.to_lowercase()).collect();
        texts.push(names.join("/").to_lowercase());
        (self.show.is_empty() || self.show.iter().any(|i| i.finds(&path, &texts)))
            && !self.hide.iter().any(|i| i.finds(&path, &texts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which of three problems `field` shows.
    fn shown(field: &str) -> Vec<usize> {
        let filter = Filter::parse(field);
        let problems: [(&str, &[&str]); 3] = [
            (
                "web/src/Order.tsx",
                &["Cannot find name 'str'.", "ts", "2304"],
            ),
            ("web/node_modules/x/a.ts", &["';' expected.", "ts", "1005"]),
            ("/home/me/.cargo/lib.rs", &["mismatched types", "rustc"]),
        ];
        (0..3)
            .filter(|i| filter.shows(Path::new(problems[*i].0), problems[*i].1))
            .collect()
    }

    #[test]
    fn a_text_is_found_in_the_message_source_code_and_path() {
        assert_eq!(shown("  "), [0, 1, 2]);
        assert_eq!(shown("cannot FIND"), [0]);
        assert_eq!(shown("rustc"), [2]);
        assert_eq!(shown("2304"), [0]);
        assert_eq!(shown("src/order"), [0]);
        assert_eq!(shown("nothing"), [0; 0]);
        assert_eq!(shown("2304, mismatched"), [0, 2], "any of them");
    }

    #[test]
    fn a_glob_names_files_and_an_exclamation_mark_hides() {
        assert_eq!(shown("**/*.ts"), [1]);
        assert_eq!(shown("*.{ts,tsx}"), [0, 1]);
        assert_eq!(shown("*.rs, 2304"), [0, 2]);
        assert_eq!(shown("!**/node_modules/**"), [0, 2]);
        assert_eq!(shown("!node_modules"), [0, 2]);
        assert_eq!(shown("ts, !expected"), [0]);
        assert_eq!(shown("*.rs, !.cargo"), [0; 0]);
    }

    #[test]
    fn what_is_still_being_typed_does_no_harm() {
        assert_eq!(shown("!"), [0, 1, 2]);
        assert_eq!(shown("!,"), [0, 1, 2]);
        assert_eq!(shown("*.{ts"), [0; 0]);
        assert_eq!(shown("!./"), [0, 1, 2]);
        assert_eq!(shown("';' expected"), [1]);
    }
}
