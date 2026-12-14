# Quickstart: Merge editor

## Setup

```sh
d=$(mktemp -d) && cd "$d" && git init -q -b main && mkdir -p src/routes
printf 'fn a() {}\n\nfn b() { 1 }\n\nfn c() {}\n' > src/routes/mod.rs
git add -A && git commit -qm base
git switch -qc agent/refund
printf 'fn a() { refund() }\n\nfn b() { 2 }\n\nfn c() {}\n' > src/routes/mod.rs && git commit -qam refund
git switch -q main
printf 'fn a() { charge() }\n\nfn b() { 3 }\n\nfn c() { log() }\n' > src/routes/mod.rs && git commit -qam charge
git switch -q agent/refund && git merge main   # stops on conflicts
cargo run -p coris -- "$d"
```

## Steps

1. Changes: `src/routes/mod.rs` under Merge Changes; press its Resolve action. Tab
   "Merging: mod.rs !", path bar "src › routes › mod.rs", "Merging main into agent/refund".
2. Two conflicts boxed in `warning`; "2 Conflicts Remaining"; `fn c` shows as a clean change.
3. Accept Incoming on the first: `success` tint, "Incoming Accepted", "Remove Incoming"; count 1.
4. Ignore the second: "Ignored · base kept"; "All conflicts handled"; Complete Merge turns primary.
5. Undo twice: both back to "No Changes Accepted". Redo twice.
6. Type in the Result inside the second conflict: "Manually Edited".
7. Close the tab: the save dialog; Save with Conflicts is not offered (none left); Save; the file is
   written, still under Merge Changes.
8. Reopen: the decisions show as "Manually Edited", no unsaved dot.
9. Complete Merge: the tab closes, the file moves to Staged Changes, the Commit button is enabled.
10. Next conflict, Collapse Unchanged Regions, Column Layout, Show Base Center, Compare Incoming with
    base, Show the commit of this line, Toggle File Blame: each as US3, US4 and US6 say.
11. With a Claude Code session in this folder: Resolve with the session's agent; the proposal fills
    the Result as "Manually Edited"; the session's transcript gains nothing.
