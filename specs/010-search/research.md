# Research: Search in the workspace

## R1: Matching

**Decision**: every query becomes a `regex::Regex`: plain text is escaped; whole word wraps it in `\b(?:…)\b`; match case off adds `(?i)`. Multi-line mode is off; a match never spans lines because lines are searched one by one.

**Rationale**: one engine for three options; `regex` is linear-time, so a hostile pattern from the field cannot hang the search, and its size limit refuses huge compiled patterns with an error we show.

**Alternatives**: `memchr` for literals plus a regex for the rest (two code paths for little gain); `grep-searcher` (a second set of crates).

## R2: Walking

**Decision**: `ignore::WalkBuilder` per folder, `build_parallel()`, `hidden(false)`, `follow_links(false)`, `parents(false)`, `ignore(false)` (no `.ignore` files, as the Files tab), `git_ignore`, `git_exclude`, `git_global` and `require_git(false)` set to "Hide ignored files"; `filter_entry` drops `.git`.

**Rationale**: the same rules as `IgnoreRules` of `001` (every `.gitignore`, `info/exclude`, the global file, applied with or without a repository), parallel and with directory pruning, which a per-entry `IgnoreRules` check cannot do.

**Alternatives**: recursing with `read_dir` and `IgnoreRules` (single-threaded, slower on 100,000 files).

## R3: Reading a file

**Decision**: skip files whose size is over 5 MiB, read the rest whole, skip it if a NUL appears in the first 8 KiB, decode lossily, test the whole text with `is_match`, then split lines (stripping `\r`) and collect matches per line.

**Rationale**: the same limits as the editor (`018`), and the whole-text test makes files without a match cost one scan.

## R4: Long lines

**Decision**: a line over 240 bytes is cut to a 240-byte window starting 40 bytes before its first match (on character boundaries), with "…" before and after where cut; match ranges are shifted and clipped to the window.

## R5: Limit and cancellation

**Decision**: one `AtomicUsize` counts matches across the folders of a search; a file whose matches pass 10,000 is cut there and the walk quits. One `AtomicBool` per search is set by a new query, a scope change, or the panel dropping; the walker checks it per entry and quits.

## R6: Streaming to the panel

**Decision**: the walk runs in `cx.background_spawn`; its threads push `FileResult`s into a shared buffer, and a foreground task takes the buffer every 50 ms (and once more when the walk ends), merges each file into its folder in path order and notifies once per batch. (The first draft used a `futures` channel; a send from the walker's own threads wakes the foreground task from a foreign thread, which GPUI's test scheduler rejects, and one render per file is wasteful at 10,000 matches.) Typing schedules the search 200 ms after the last key (a timer task replaced on every change); Enter runs it at once.

## R7: Highlights in the editor

**Decision**: per open document, one `TextDecorationCollection` (the match highlight background and `foreground-bright` text) and one `LineDecorationCollection` whose provider returns the current match's row with the `elevated` background. Decorations follow edits by themselves; the counter's N is the number of live ranges, K the index of the current one. The provider holds a fixed row, so on each edit the editor entity hands the collection a new provider for the row the current range now starts on.

**Rationale**: both are the widget's own APIs, so highlights move with typing without our code.

## R8: Keys

**Decision**: actions `FindInWorkspace` (cmd-shift-f / ctrl-shift-f), `NextMatch` (f4) and `PreviousMatch` (shift-f4) in the `Shell` key context, bound per platform as Save and Close are (`018`, R10).

## R9: The status bar position

**Decision**: the status bar reads the active document's `cursor_position()` at render; the Shell re-renders on the editor's `Change` and on cursor moves through a subscription that notifies.

## Measured (T019)

SC-004, `search::tests::first_results_within_a_second_on_100_000_files` (ignored; run with `cargo test --release -p coris_project -- --ignored`) on 100,000 small files, Apple silicon, release build: first result after 7–19 ms, whole search 565–675 ms over two runs. The interface adds at most one 50 ms batch before the first result shows.
