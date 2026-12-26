# Icons

Two vendored icon sets, embedded into the binary by `crates/coris_ui/src/icons/`. Codicons are the
only interface icons (design `3f880c2`, spec `063`): the app draws no Lucide icon, and the icons
that `gpui-kit`'s dialog, button and input ask for are answered with codicons by
`crates/coris_ui/src/assets.rs`.

## `codicons/`: interface icons

- Source: [microsoft/vscode-codicons](https://github.com/microsoft/vscode-codicons), `src/icons/*.svg`
  on `main`, fetched 2026-12-12; the `layout-sidebar-*` icons from the npm package
  `@vscode/codicons` 0.0.46, `src/icons/`; the `layout-panel*` and `screen-*` icons from its
  0.0.46-24, fetched 2026-12-24. `history` and `run-all` fetched 2026-12-14;
  `worktree` fetched 2026-12-16; `expand-all` fetched 2026-12-21; the icons that replaced Lucide
  (`063`) fetched 2026-12-22; `repo-forked` (`064`) fetched 2026-12-22;
  `output` (`083`, `073`), `pass` and `circle-slash` (`073`) fetched 2026-12-23;
  `references` (`019`) taken from the design's `References.dc.html`, 2026-12-23;
  `lightbulb` (`075`) taken from the design's `CodeEdits.dc.html`, 2026-12-23;
  `beaker`, `run-errors` and `send` (`077`) taken from the design's `Tests.dc.html`, 2026-12-24;
  `call-outgoing` and `symbol-method` (`078`) taken from the design's `PeekCalls.dc.html`,
  2026-12-24; `save-as` (`079`) taken from the design's `Diagrams.dc.html`, 2026-12-24;
  `wand` (`086`) taken from the design's `ProjectFormatter.dc.html`, 2026-12-25; `code-review` (`087`)
  taken from the design's `CodeReview.dc.html`, 2026-12-26; `mail`, `list-unordered` and
  `debug-pause` (`089`) taken from the design's `SessionMessages.dc.html`, 2026-12-26; `git-pull-request`,
  `git-pull-request-draft`, `git-pull-request-closed` and `comment-unresolved` (`074`) taken from the design's
  `PullRequest.dc.html`, 2026-12-26; `clockface` (`082`) taken from the design's `TestsAfterTurn.dc.html`,
  2026-12-26; `unlock` and `zap` (`091`) taken from the design's `FolderContents.dc.html`, 2026-12-26.
- License: CC BY 4.0, in `codicons/LICENSE`.
- Only the icons named in the `codicons!` table of `crates/coris_ui/src/icons/mod.rs` are kept. To add
  one, copy its SVG from the source into this folder and add a variant to that table. The SVGs draw
  with `currentColor`; `icons::codicon` gives each one its color.

## `commands.svg`: the Commands button

The one interface icon that is not a codicon, as in the design (README › Icons): a slash in a
rounded square on the 16 px grid with 1 px lines, copied from `screens/Main.dc.html`. Coris's own
drawing, outside `codicons/` so that folder holds only Microsoft's files.

## `material/`: file and folder icons

- Source: [Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme),
  the npm package `material-icon-theme` 5.41.0 (the GitHub repository has no `folder-*-open` icons;
  the package builds them).
- License: MIT, in `material/LICENSE`.
- Generated, do not edit by hand. To update:

  ```sh
  npm pack material-icon-theme
  mkdir -p /tmp/mat && tar -xzf material-icon-theme-*.tgz -C /tmp/mat
  python3 scripts/material-icons.py /tmp/mat/package
  ```

  The script copies the dark-theme SVGs here, removes the ones no longer used, and writes
  `crates/coris_ui/src/icons/material_table.rs` from `dist/material-icons.json`: the same file name,
  extension and folder name maps VS Code reads.
