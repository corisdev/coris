# Contract: core API

Names and behavior are the contract. No GPUI, `git2` or editor type appears (constitution I, V).

## `coris_project::edit`

```rust
pub struct Sel { pub range: Range<usize>, pub reversed: bool }
pub struct Edit { pub span: Range<usize>, pub text: String, pub selections: Vec<Sel> }
pub struct CommentForms { pub line: Option<&'static str>, pub block: Option<(&'static str, &'static str)> }

pub fn comment_forms(path: &Path) -> CommentForms;

// US2
pub fn toggle_line_comment(text: &str, sels: &[Sel], forms: &CommentForms) -> Option<Edit>;
pub fn toggle_block_comment(text: &str, sels: &[Sel], forms: &CommentForms) -> Option<Edit>;
pub fn move_lines(text: &str, sels: &[Sel], down: bool) -> Option<Edit>;
pub fn copy_lines(text: &str, sels: &[Sel], down: bool) -> Option<Edit>;
pub fn duplicate(text: &str, sels: &[Sel]) -> Option<Edit>;

// US4
pub fn line_ends(text: &str, sels: &[Sel]) -> Vec<Sel>;
pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>>;
pub fn next_occurrence(text: &str, sels: &[Sel], needle: &str, whole_word: bool) -> Option<Range<usize>>;
pub fn occurrences(text: &str, needle: &str, whole_word: bool) -> Vec<Range<usize>>;

// US5: `not_code` are the strings and comments, in order
pub fn matching_bracket(text: &str, offset: usize, not_code: &[Range<usize>]) -> Option<usize>;
pub fn expand(text: &str, sel: &Sel, not_code: &[Range<usize>]) -> Sel;
```

Rules:

- `None` when the text would not change: the first line moved up, only blank lines commented, no form.
- Applying `Edit` changes nothing outside `span`. `selections` lie in the new text, on character
  boundaries, and do not overlap; the active one stays first.
- Lines two selections touch are handled once. Touching groups of lines move as one; a group at the
  edge of the file stays while the others move.
- A selection that ends at column 0 does not touch that line.
- Moving or copying a last line without a newline keeps the file without one.
- `next_occurrence` searches from the end of the active selection, wraps, and skips what is selected;
  `None` once all are.
- A word is letters, digits and `_`, by Unicode.
- `expand` of the whole text returns it unchanged.

## `coris_project::doc`

```rust
/// The text as the editor holds it (LF, no byte order mark) and what it had.
pub fn normalize(raw: &str) -> (String, TextFormat);   // was private
```

## `coris_git`

```rust
pub fn changed_rows(old: &str, new: &str) -> Vec<Range<usize>>;
/// The change after (or before) `row`, wrapping; `None` without changes.
pub fn next_change(rows: &[Range<usize>], row: usize, forward: bool) -> Option<usize>;
```

`next_change` returns the first row of the change. Backward, the change holding `row` is skipped. The
caller clamps the row to the last line (US1.5).

## `coris_workspace::palette`

```rust
pub enum Scope { /* … */ Line }                       // prefix ':' in Mode::Files
/// "42" or "42:7", counted from 1; `None` for empty, zero or not a number.
pub fn parse_line(text: &str) -> Option<(u32, u32)>;  // column 1 when left out
```

A number too large for `u32` counts as the largest, so it goes to the last line.

## `coris_settings`

`EditorSettings.render_whitespace: bool`, key `editor.render_whitespace`, default `false`.
