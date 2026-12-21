# Contract: `coris_project::search` additions

Public API added or changed by `055`. No ACP, LSP or `git2` type appears; `ignore::gitignore::Gitignore` stays private to the module (constitution V does not cover `ignore`, but the field is private anyway).

```rust
/// The include and exclude fields of the Search tab, parsed.
pub struct PathFilter { /* private */ }

impl PathFilter {
    /// `folders`: the workspace's folder names when it has more than one,
    /// else empty. Err: a message for the summary line.
    pub fn parse(include: &str, exclude: &str, folders: &[&str]) -> Result<PathFilter, String>;
    /// The filter for one folder; None = this folder is not searched.
    pub fn folder(&self, name: &str) -> Option<FolderFilter>;
}

#[derive(Clone, Default)]
pub struct FolderFilter { /* private */ }

impl FolderFilter {
    /// Limits the search to these files, relative to the folder.
    pub fn only(self, files: HashSet<PathBuf>) -> FolderFilter;
    pub fn walks(&self, rel_dir: &Path) -> bool;
    pub fn searches(&self, rel_file: &Path) -> bool;
}

pub struct SearchOptions {
    pub hide_ignored: bool,
    pub limit: usize,
    pub filter: FolderFilter, // new
}

/// "Find in Folder…": the "files to include" text for `rel` in a folder.
/// `folder` is Some(name) only in a multi-folder workspace.
pub fn folder_include(folder: Option<&str>, rel: &Path) -> String;

/// The query Find in Workspace starts with, from an editor's text and
/// selection (byte range); None = keep the field as it is.
pub fn seed(text: &str, selection: Range<usize>, regex: bool) -> Option<String>;
```

## Behavior table (core tests)

| Include | Exclude | Path | Searched |
|---|---|---|---|
| `*.rs` | | `a/b/c.rs` | yes |
| `*.rs` | | `c.toml` | no |
| `src` | | `x/src/a.rs` | yes |
| `src/ui` | | `x/src/ui/a.rs` | yes |
| `./src` | | `x/src/a.rs` | no |
| `./src/ui` | | `src/ui/w/a.rs` | yes (walks only `src`, `src/ui`) |
| `*.{rs,toml}` | | `Cargo.toml` | yes |
| | `tests, *.lock` | `crates/a/tests/t.rs` | no |
| `*.rs` | `gen` | `gen/a.rs` | no (exclude wins) |
| `src/` | | `src/a.rs` | yes (trailing `/`) |
| `A.rs` | | `a.rs` | no (case-sensitive) |
| `./app` (folders `app`, `lib`) | | folder `lib` | folder not searched |
| `./src` (folders `app`, `lib`) | | `src/a.rs` in either folder | yes (`src` names no folder: applies to every folder) |
| `a\,b` | | `x/a,b` | yes (escaped comma does not split) |
| `src/[a` | | — | Err |

| `folder_include` input | Output |
|---|---|
| `None`, `src/ui` | `./src/ui` |
| `Some("app")`, `src/ui` | `./app/src/ui` |
| `Some("app")`, `` | `./app` |
| `None`, `` | `` |
| `None`, `a,b/[x]` | `./a\,b/\[x\]` |

| `seed` input | Output |
|---|---|
| `"let parse_args = 1"`, 4..14, false | `parse_args` |
| same text, 6..6 (inside word), false | `parse_args` |
| `"a.b"`, 0..3, true | `a\.b` |
| `"a\nb"`, 0..3 | None |
| `"a  b"`, 2..2 (between spaces) | None |
