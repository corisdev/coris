# Contract: core search API

```rust
pub mod search {
    pub const MAX_FILE_BYTES: u64 = crate::doc::MAX_FILE_BYTES;
    pub const LIMIT: usize = 10_000;

    pub struct Query { pub text: String, pub match_case: bool, pub whole_word: bool, pub regex: bool }
    impl Query { pub fn matcher(&self) -> Result<Matcher, String>; }

    pub struct Matcher { /* wraps the regex */ }
    impl Matcher {
        /// Matches of `text` line by line, as the result list shows them.
        pub fn lines(&self, text: &str) -> Vec<LineMatch>;
        /// Byte ranges of every match in `text`, for highlights.
        pub fn ranges(&self, text: &str) -> Vec<Range<usize>>;
    }

    pub struct SearchOptions { pub hide_ignored: bool, pub limit: usize }
    pub struct Outcome { pub truncated: bool, pub cancelled: bool }

    /// Walks `root`, calling `found` once per file with matches. `count` is
    /// shared by the folders of one search, for the limit.
    pub fn search_folder(
        root: &Path,
        matcher: &Matcher,
        options: &SearchOptions,
        cancel: &AtomicBool,
        count: &AtomicUsize,
        found: &(dyn Fn(FileResult) + Sync),
    ) -> Outcome;
}
```

No `regex` or `ignore` type is public. Nothing is written or executed.

## UI events (coris_ui, internal)

`SearchEvent::Open { path, line, column, matcher }` from the panel to the shell.
