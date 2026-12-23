//! Git patches as before-and-after texts: version 2 sends an edit as the
//! changed paths and a patch, version 1 as the two texts Coris draws.

/// One hunk's text before and after, its context lines in both. Each line
/// keeps its line feed, so one added after the last is not a change of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hunk {
    pub old: String,
    pub new: String,
}

/// The hunks of each file of the patch, in its order. A file without hunks
/// (binary, renamed only) is an empty list.
pub(super) fn files(patch: &str) -> Vec<Vec<Hunk>> {
    let mut files: Vec<Vec<Hunk>> = Vec::new();
    let mut lines = patch.lines().peekable();
    let git = patch.starts_with("diff --git ");
    while let Some(line) = lines.next() {
        if line.starts_with("diff --git ") || (!git && line.starts_with("--- ")) {
            files.push(Vec::new());
            continue;
        }
        let Some((mut old_left, mut new_left)) = hunk_size(line) else {
            continue;
        };
        let (mut old, mut new) = (String::new(), String::new());
        // The counts say where the hunk ends: a removed line may itself
        // look like a header.
        while old_left > 0 || new_left > 0 {
            let Some(line) = lines.next() else { break };
            // A blank context line may have lost its space.
            let (sign, text) = match line.split_at_checked(1) {
                Some((sign @ ("-" | "+" | " "), text)) => (sign, text),
                _ => (" ", line),
            };
            let feed = match lines.next_if(|l| l.starts_with('\\')) {
                Some(_no_line_feed) => "",
                None => "\n",
            };
            if sign != "+" {
                old.extend([text, feed]);
                old_left = old_left.saturating_sub(1);
            }
            if sign != "-" {
                new.extend([text, feed]);
                new_left = new_left.saturating_sub(1);
            }
        }
        if files.is_empty() {
            files.push(Vec::new());
        }
        if let Some(file) = files.last_mut() {
            file.push(Hunk { old, new });
        }
    }
    files
}

/// `@@ -1,3 +1,4 @@`: the lines before and after.
fn hunk_size(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.strip_prefix("@@ -")?.split(' ');
    let count = |range: &str| match range.split_once(',') {
        Some((_, n)) => n.parse().ok(),
        None => Some(1),
    };
    let old = count(parts.next()?)?;
    let new = count(parts.next()?.strip_prefix('+')?)?;
    Some((old, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(old: &str, new: &str) -> Hunk {
        Hunk {
            old: old.into(),
            new: new.into(),
        }
    }

    #[test]
    fn a_hunk_is_its_text_before_and_after() {
        let patch = "diff --git a/a b.rs b/a b.rs\n--- a/a b.rs\n+++ b/a b.rs\n\
                     @@ -1,3 +1,3 @@ fn main() {\n one\n-two\n+TWO\n three\n\
                     @@ -9 +9,2 @@\n nine\n+ten\n";
        assert_eq!(
            files(patch),
            [vec![
                hunk("one\ntwo\nthree\n", "one\nTWO\nthree\n"),
                hunk("nine\n", "nine\nten\n")
            ]]
        );
    }

    #[test]
    fn new_deleted_and_renamed_files() {
        let patch = "diff --git a/new b/new\nnew file mode 100644\n--- /dev/null\n+++ b/new\n@@ -0,0 +1,2 @@\n+a\n+b\n\
                     diff --git a/gone b/gone\ndeleted file mode 100644\n--- a/gone\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
                     diff --git a/was b/is\nsimilarity index 100%\nrename from was\nrename to is\n";
        assert_eq!(
            files(patch),
            [vec![hunk("", "a\nb\n")], vec![hunk("x\n", "")], vec![]]
        );
    }

    /// Lines that look like headers, and no line feed at the end.
    #[test]
    fn the_counts_end_a_hunk() {
        let patch = "--- a/f\n+++ b/f\n@@ -1,3 +1,2 @@\n--- old\n-@@ -1 +1 @@\n-end\n\\ No newline at end of file\n+++ new\n+end\n";
        assert_eq!(
            files(patch),
            [vec![hunk("-- old\n@@ -1 +1 @@\nend", "++ new\nend\n")]]
        );
        assert_eq!(
            files("--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n\n-b\n+c\n"),
            [vec![hunk("\nb\n", "\nc\n")]]
        );
        assert!(files("no patch at all\n").is_empty());
        // Cut short: what is there is kept.
        assert_eq!(
            files("@@ -1,5 +1,5 @@\n a\n-b"),
            [vec![hunk("a\nb\n", "a\n")]]
        );
    }
}
