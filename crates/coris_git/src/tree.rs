//! The folder tree of a list of paths, laid out as VS Code lays out a change
//! list: folders before files, each sorted by name, and a folder with only
//! one folder in it joined to it ("coris_ui / src").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One row of the laid out tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeEntry {
    /// A folder (or a chain of folders), its names joined with " / ".
    Dir {
        label: String,
        /// The full path of the last folder of the chain, `/`-separated:
        /// what names it when it is folded.
        path: String,
        depth: u8,
    },
    /// The file at `index` of the input.
    File { index: usize, depth: u8 },
}

#[derive(Default)]
struct Node {
    dirs: BTreeMap<String, Node>,
    files: Vec<(String, usize)>,
}

/// Lays out `paths` (relative, with `/` or the platform's separator). The
/// order of the input is the order of the files with the same name.
pub fn layout<P: AsRef<Path>>(paths: &[P]) -> Vec<TreeEntry> {
    let mut root = Node::default();
    for (index, path) in paths.iter().enumerate() {
        let parts: Vec<String> = path
            .as_ref()
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let Some((file, dirs)) = parts.split_last() else {
            continue;
        };
        let mut node = &mut root;
        for dir in dirs {
            node = node.dirs.entry(dir.clone()).or_default();
        }
        node.files.push((file.clone(), index));
    }
    let mut out = Vec::new();
    emit(&root, &PathBuf::new(), 0, &mut out);
    out
}

fn emit(node: &Node, at: &Path, depth: u8, out: &mut Vec<TreeEntry>) {
    for (name, child) in &node.dirs {
        // Join a chain of folders that each hold only a folder.
        let mut labels = vec![name.as_str()];
        let mut path = at.join(name);
        let mut last = child;
        while last.files.is_empty() && last.dirs.len() == 1 {
            let (next, inner) = last.dirs.iter().next().expect("one folder");
            labels.push(next.as_str());
            path = path.join(next);
            last = inner;
        }
        out.push(TreeEntry::Dir {
            label: labels.join(" / "),
            path: path.to_string_lossy().replace('\\', "/"),
            depth,
        });
        emit(last, &path, depth.saturating_add(1), out);
    }
    let mut files = node.files.clone();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, index) in files {
        out.push(TreeEntry::File { index, depth });
    }
}

#[cfg(test)]
mod tests {
    use super::{TreeEntry, layout};

    fn shape(paths: &[&str]) -> Vec<String> {
        layout(paths)
            .into_iter()
            .map(|e| match e {
                TreeEntry::Dir { label, depth, .. } => format!("dir {label} @{depth}"),
                TreeEntry::File { index, depth } => format!("{} @{depth}", paths[index]),
            })
            .collect()
    }

    #[test]
    fn folders_come_before_files_and_each_is_sorted() {
        assert_eq!(
            shape(&["z.md", "src/b.rs", "a.md", "src/a.rs", "docs/x.md"]),
            [
                "dir docs @0",
                "docs/x.md @1",
                "dir src @0",
                "src/a.rs @1",
                "src/b.rs @1",
                "a.md @0",
                "z.md @0",
            ]
        );
    }

    #[test]
    fn a_folder_holding_only_a_folder_is_joined_to_it() {
        assert_eq!(
            shape(&[
                "crates/coris_git/src/graph.rs",
                "crates/coris_git/tests/graph.rs",
                "crates/coris_ui/src/theme.rs",
                "crates/coris_ui/src/chat.rs",
            ]),
            [
                "dir crates @0",
                "dir coris_git @1",
                "dir src @2",
                "crates/coris_git/src/graph.rs @3",
                "dir tests @2",
                "crates/coris_git/tests/graph.rs @3",
                "dir coris_ui / src @1",
                "crates/coris_ui/src/chat.rs @2",
                "crates/coris_ui/src/theme.rs @2",
            ]
        );
        assert_eq!(
            shape(&["a/b/c/d.rs"]),
            ["dir a / b / c @0", "a/b/c/d.rs @1"]
        );
    }

    #[test]
    fn the_path_of_a_joined_folder_is_the_whole_chain() {
        let entries = layout(&["a/b/c/d.rs"]);
        assert_eq!(
            entries[0],
            TreeEntry::Dir {
                label: "a / b / c".into(),
                path: "a/b/c".into(),
                depth: 0
            }
        );
    }
}
