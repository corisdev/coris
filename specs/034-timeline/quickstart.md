# Quickstart: checking the Timeline view

## Automated

```sh
cargo test -p coris_git file_
cargo test -p coris_agent file_edits
cargo test -p coris_workspace local_history
cargo test -p coris_workspace timeline
cargo test -p coris_ui timeline
```

then the three quality gates of `CLAUDE.md`.

## A repository to walk through

```sh
rm -rf /tmp/timeline-demo && mkdir -p /tmp/timeline-demo/api/src/routes && cd /tmp/timeline-demo/api
git init -q && git config user.email you@example.com && git config user.name You
for i in $(seq 1 55); do echo "// v$i" > src/routes/orders.rs; git add -A; git commit -qm "orders v$i"; done
git mv src/routes/orders.rs src/routes/order.rs && git commit -qm "rename orders.rs"
for i in $(seq 56 60); do echo "// v$i" > src/routes/order.rs; git commit -qam "order v$i"; done
git -c user.email=mate@example.com -c user.name=Teammate commit -q --allow-empty-message --allow-empty -m "empty"
# hooks and a filter that would fail if anything ran them (SC-004)
printf '#!/bin/sh\nexit 1\n' > .git/hooks/post-checkout && chmod +x .git/hooks/post-checkout
echo '*.rs filter=boom' > .gitattributes && git config filter.boom.smudge false
cd /Volumes/Data/Projects/Personal/shoaldev/coris
cargo run -p coris -- /tmp/timeline-demo/api
```

## Walk-through

| Step | Expected |
|---|---|
| Open `src/routes/order.rs`, click the clock icon after Tasks | Title "Timeline", Pin / Refresh / Filter on the right; "order.rs api · src/routes"; 50 commits, "You" as author, relative times; "Load more" |
| Load more | The remaining 11 commits, including those before the rename; "Load more" gone |
| Click "orders v2" | Diff "order.rs (<v1 id>) ↔ (<v2 id>)": `// v1` → `// v2`; the oldest entry's left side is empty |
| Right-click a commit two back | Compare with File, Restore Contents, Copy Commit ID enabled; Open Session disabled |
| Restore Contents | Buffer shows the old text, tab modified, nothing written (`git status` clean); Undo brings the current text back |
| Copy Commit ID | Full 40-character id on the clipboard |
| Edit and save three times (once with no change) | Two "File Saved · local history" entries appear within 2 s; clicking the newer compares it with the older |
| Restart Coris | The saves are still listed; `~/Library/Application Support/Coris/local-history.sqlite3` (or `~/.local/share/coris/…`) exists; nothing new in the folder |
| Ask an agent to edit the file in two turns | Two "Edited by <agent>" entries with the session title and counts; click shows exactly that edit; Open Session selects the session at that turn; reject one in review → "rejected" |
| Pin, open another file | The timeline stays on `order.rs`; unpin follows the active tab |
| Filter: uncheck Git History, restart | Only agent edits and saves; the filter is still off after the restart |
| Close every editor | "Open a file to see its history" |
| A file outside any repository with no saves | "No history for this file" |
| Visual | `cargo run -p coris_ui --features visual-test --example shot -- /tmp/timeline-demo/api /tmp/timeline.png timeline` compared with `screens/Timeline.dc.html` |

Nothing in the folder was executed: the failing hook and filter never report an error, and no `git` process appears while the view reads (SC-004, checked by the test in `coris_git`).
