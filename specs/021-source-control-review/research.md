# Research: Diff view, hunk staging and branches

All decisions below resolve the Technical Context of [plan.md](./plan.md); none is left open.

## R1. Reading a diff: `git2`, not `git diff`

- **Decision**: `coris_git::diff` uses `git2`: `diff_index_to_workdir` (with untracked files included and their content shown, recursing into untracked directories, pathspec limited to the file) for the Changes side, `diff_tree_to_index` with HEAD's tree (or no tree in an empty repository) for the Staged side. Each `git2::Patch` is converted to our `FileDiff` with 3 lines of context, rename detection on (`find_similar`), and binary detection from the delta flags.
- **Rationale**: reading must not run repository code (constitution III, FR-015). `git diff` runs `diff.<driver>.textconv` and `diff.external` programs from `.git/config`; libgit2 runs neither, nor external `filter.<driver>` processes, nor hooks. It is already the read path of `004` (status, refs) and avoids a process per click.
- **Alternatives considered**: `git diff --no-ext-diff --no-textconv` (still spawns a process per diff and needs care for every config key that runs a program); a pure-Rust text diff of blobs (would differ from what `git apply` expects and from what git shows elsewhere).

## R2. The texts for highlighting

- **Decision**: `FileDiff` carries the old and new full texts (`old_text`, `new_text`, `None` for binary or absent sides; the old text of the Changes side is the index blob, the new text the working file, read through `git2` and the filesystem). The UI runs one `SyntaxHighlighter` per side on the background executor and maps each line's byte range to its styles.
- **Rationale**: tree-sitter needs whole files to color correctly (a hunk may start inside a comment or string). The highlighter and the One Dark Pro theme are the editor's (`018`), so colors match the editor tab.
- **Alternatives considered**: highlighting only the hunk lines (wrong colors across multi-line constructs); syntect (a second highlighter with other colors).

## R3. One hunk as a patch, applied with `git apply`

- **Decision**: `hunk_patch(diff, hunk)` writes a minimal unified patch: `diff --git a/<old> b/<new>`, the mode lines when the file is new or deleted, `--- a/<old>` (or `/dev/null`), `+++ b/<new>`, then the hunk's own `@@ -a,b +c,d @@` header and lines, with `\ No newline at end of file` after a line that has none. It is applied on stdin with `git apply --cached --whitespace=nowarn -` (stage), `git apply --cached --reverse --whitespace=nowarn -` (unstage), `git apply --reverse --whitespace=nowarn -` (discard), through `run_git` of `004` (no shell, `GIT_TERMINAL_PROMPT=0`).
- **Rationale**: this is what `git add -p` does internally; git checks the context lines, so a hunk that no longer matches the index or the file is refused and nothing changes (spec US2 scenario 7). Other hunks of the file are untouched because they are not in the patch. Line endings, modes and the index's stat data are handled by git.
- **Alternatives considered**: rewriting the index blob with `git2` (must reimplement whitespace, CRLF and mode handling, and bypasses git's own checks); `git add -p` driven over a PTY (fragile).
- **Untracked files**: the Changes diff of an untracked file is one hunk of added lines. Staging it runs `git add -- <path>` (the whole file is the hunk); discarding it is the file discard of `004` (delete) after the same dialog. No `git add -N`, which would change what `004` shows.

## R4. Which hunk the UI acts on

- **Decision**: each `Hunk` carries its index in the `FileDiff` and its header ranges. The UI sends `(path, side, hunk index, the FileDiff it drew)`; `coris_git` builds the patch from that `FileDiff`, so the patch is exactly what the user saw. If the files moved on since, `git apply` refuses and the diff is read again (US2 scenario 7).
- **Rationale**: no second read between what is shown and what is applied, and no guessing.

## R5. Switching branches

- **Decision**: `switch(name)` runs `git switch <name>` for a local branch. For a remote branch `origin/x`: if a local `x` exists, `git switch x`; otherwise `git switch --track origin/x` (creates `x` tracking it). `create_branch(name, start)` runs `git switch -c <name> [<start>]`. The current branch is never re-switched (no-op).
- **Refused switch**: git exits non-zero with "Your local changes to the following files would be overwritten by checkout:" followed by tab-indented paths, then "Please commit your changes or stash them before you switch branches." `coris_git` parses that list into `GitError::WouldOverwrite { files }`; any other failure stays `GitError::Command` (error dialog). Untracked files that would be overwritten ("The following untracked working tree files would be overwritten") map to the same variant.
- **The four choices** (spec clarification): Cancel does nothing. Stash & Switch: `git stash push --include-untracked -m "Coris: changes from <old branch>"` then `switch`. Migrate Changes: same stash, `switch`, then `git stash pop`; if the pop conflicts, git keeps the stash and leaves conflicts in the index; `coris_git` returns `Ok(SwitchOutcome::MigratedWithConflicts)` so the UI tells the user, and the files appear in Merge Changes. Force Switch: after the second, destructive confirm, `git switch --discard-changes <name>`.
- **Rationale**: mirrors VS Code's choices with git's own commands; nothing is lost except on Force, which asks twice.
- **Alternatives considered**: `git checkout` (overloaded; `switch` refuses paths and is clearer); checking dirtiness ourselves before switching (git knows exactly which files collide; a clean pre-check would refuse switches git allows).

## R6. Branch names

- **Decision**: `is_valid_branch_name(name)` calls `git2::Branch::name_is_valid` (libgit2's ref-format rules, no process). The picker shows the reason under the field: empty, invalid characters, or "A branch named <name> already exists" (checked against `branch_choices`). Git's own refusal at create time still goes to the field.
- **Rationale**: immediate feedback while typing, without running anything.

## R7. The picker's list

- **Decision**: `branch_choices()` returns local branches (current first, then by last commit time, newest first) and remote branches (excluding `<remote>/HEAD`, newest first), each with its upstream and last commit time, read with `git2` like `004`'s `refs`. Filtering is a case-insensitive substring match in the UI.
- **Rationale**: matches VS Code's ordering by recency; hundreds of branches filter in memory instantly.

## R8. Diff tabs in the center column

- **Decision**: `CenterTab::Diff(DiffId)`; a `Diffs` entity owns the open diff tabs: key `(repo root, path, side)` for one file, `(repo root, group)` for View Changes / View Staged Changes. A click on a row opens or shows the tab with that key (FR-001). The tab label is "<file> (Working Tree)" or "<file> (Index)" as in VS Code, "Changes" / "Staged Changes" for group tabs. Tabs sit after the file tabs in the bar, use the same close mark, and are not saved in the layout (they hold no state worth restoring).
- **Reload**: a diff tab reads again when the git panel's status of its repository changes (after any write, watcher event or window focus), so FR-005 rides on `004`'s reload; a tab whose file has no change left shows "No changes" (US2 scenario 5).
- **Rationale**: same tab model as editors (`018`), no new layout state.

## R9. Rendering and performance

- **Decision**: `diff_view` flattens a `FileDiff` into display rows (hunk header, context, added, removed; Split pairs removed and added lines of a block side by side, padding the shorter side with empty rows) once per read, then draws them in a `uniform_list` of `LINE_HEIGHT_CODE` (21) rows. Highlighting runs on the background executor after the rows are shown; colors fill in when ready.
- **Rationale**: SC-003 (5,000 lines under 1 s, smooth scroll); same virtualized list as Files.
- **Hover actions**: each hunk header row has a group hover showing Stage/Unstage and Discard at the right (the `004` change-row pattern); in Split they sit in the new side's column.

## R10. `SampleRepository` and the `Repository` trait

- **Decision**: the new methods go on `coris_git::Repository`. `SampleRepository` (now `#[cfg(test)]` in `coris_ui`) returns `GitError::Unsupported` for diff and branch calls; window tests of this feature use `GitRepository` over temporary repositories, as `004`'s real-repository test already does.
- **Rationale**: one trait, one real implementation; no sample data (spec: real data only).

## R11. Open editors and branch switches

- **Decision**: after a switch, open editor tabs reload their files through `018`'s existing check on directory changes. A tab with unsaved edits whose file changed on disk keeps the `018` behavior (it is marked changed on disk; nothing is overwritten). Before a switch, unsaved editor buffers are not saved automatically.
- **Rationale**: no new editor behavior; git decides what the switch may touch.
