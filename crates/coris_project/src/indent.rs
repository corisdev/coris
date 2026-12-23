//! How a file is indented, read from its text (`075` R12).

/// Lines looked at.
const LINES: usize = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indent {
    /// 2, 4 or 8.
    pub size: usize,
    pub tabs: bool,
}

impl Default for Indent {
    fn default() -> Self {
        Self {
            size: 2,
            tabs: false,
        }
    }
}

/// The indentation most lines of `text` go one step deeper by; 2 spaces when
/// none does. With tabs the size is how wide they are, which no text tells:
/// 4.
pub fn detect(text: &str) -> Indent {
    let (mut tabs, mut steps) = (0usize, [0usize; 3]);
    let mut before = 0;
    for line in text.lines().take(LINES) {
        let body = line.trim_start();
        // The ` *` of a block comment is one deeper than its code.
        if body.is_empty() || body.starts_with('*') {
            continue;
        }
        if line.starts_with('\t') {
            tabs += 1;
            continue;
        }
        let depth = line.len() - line.trim_start_matches(' ').len();
        match depth.checked_sub(before) {
            Some(2) => steps[0] += 1,
            Some(4) => steps[1] += 1,
            Some(8) => steps[2] += 1,
            _ => {}
        }
        before = depth;
    }
    let most = steps.iter().copied().max().unwrap_or(0);
    if tabs > 0 && tabs >= most {
        return Indent {
            size: 4,
            tabs: true,
        };
    }
    let sizes = [2, 4, 8].into_iter().zip(steps);
    sizes
        .filter(|(_, n)| *n > 0 && *n == most)
        .map(|(size, _)| Indent { size, tabs: false })
        .next()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spaces(size: usize) -> Indent {
        Indent { size, tabs: false }
    }

    #[test]
    fn the_step_most_lines_take_is_the_indentation() {
        for size in [2, 4, 8] {
            let step = " ".repeat(size);
            let text =
                format!("a {{\n{step}b {{\n{step}{step}c\n{step}}}\n}}\nd {{\n{step}e\n}}\n");
            assert_eq!(detect(&text), spaces(size));
        }
        assert!(detect("a {\n\tb {\n\t\tc\n\t}\n}\n").tabs);
    }

    #[test]
    fn a_text_that_says_nothing_has_two_spaces() {
        for text in ["", "a\nb\n", "\n\n", "/**\n * x\n */\nfn a() {}\n"] {
            assert_eq!(detect(text), spaces(2), "{text:?}");
        }
    }

    #[test]
    fn comments_and_aligned_lines_do_not_decide() {
        let text = "/**\n * Adds.\n */\nfn add(a: u32,\n       b: u32) {\n    a + b\n}\nfn b() {\n    1\n}\n";
        assert_eq!(detect(text), spaces(4));
        // Mostly tabs, with one line of spaces.
        assert!(detect("a\n\tb\n\tc\n\td\n    e\n").tabs);
        assert_eq!(detect("a\n    b\nc\n    d\ne\n\tf\n"), spaces(4));
    }
}
