# Research: Codicons everywhere

Sources checked on 2026-12-22: the design screens at `3f880c2`, the `@vscode/codicons` npm
package 0.0.46 and `microsoft/vscode-codicons` `main`, `gpui-kit` 0.13.0 (`gpui-kit-assets`,
`gpui-component`), and every `IconName` use in `crates/coris_ui` and `crates/coris`.

## R1. Which codicons the design uses

Every `viewBox="0 0 16 16"` SVG of `screens/*.dc.html` was matched by its path data against the
codicon sources. Result: 100 distinct codicons and one drawing that is no codicon (the Commands
button, R6). The only codicon whose paths differ between the npm package and `main` is `close`
(and `watch`), and the design uses the `main` version, which is also the one already vendored.

**Decision**: vendor codicons from `microsoft/vscode-codicons` `main`, `src/icons/<name>.svg`,
unchanged, as `assets/icons/README.md` already does. Only the codicons the app draws are kept
(104 after this change, from 60).

**Alternatives**: the codicon font (one 80 KB file, every glyph; rejected: needs text shaping for
icons and ships 500 unused glyphs); the npm package (rejected: older `close`).

## R2. How the app draws icons today

- 189 uses of `gpui_kit::assets::IconName` (Lucide) in 29 files of `coris_ui`, through
  `widgets::icon(name, side, token)`, `Button::icon`, `Icon::new` and a few `name.path()` calls.
  `assets.rs` embeds 48 extra Lucide icons with `icon_assets!` (`ExtraIcons`).
- 31 uses of `icons::codicon(Codicon, side, token)` (right sidebar), backed by the `codicons!`
  table of `icons/mod.rs`.
- `widgets::spinning(svg, id)` turns any SVG; spinners use it with `LoaderCircle`.

**Decision**: one way to draw an interface icon: `Codicon`.
- `impl IconNamed for Codicon` (path `icons/codicons/<name>.svg`), so `Button::icon(Codicon::Close)`
  and `Icon::new(Codicon::…)` take it directly (`gpui-component` has `impl<T: IconNamed> From<T>
  for Icon`).
- `widgets::icon` takes a `Codicon` instead of an `IconName`; its callers change only the name.
  `icons::codicon` and `widgets::icon` do the same thing; `widgets::icon` is removed and its
  callers use `icons::codicon` (same arguments), so there is one helper.
- `ExtraIcons` and its `icon_assets!` list are removed; the asset tests that load Lucide paths are
  rewritten for codicons.

**Alternatives**: serve codicon bytes under the Lucide paths and leave the 189 call sites alone
(rejected: names in code would lie about the shape, one Lucide name is used for two meanings,
`Square` as Stop and as Docker, and SC-001 could not be checked).

## R3. Icons drawn inside gpui-kit components

The app uses these components: `input`, `tooltip`, `resizable`, `text`, `highlighter`, `scroll`,
`dialog`, `button`. Of these, only three draw icons of their own:

| Component | Lucide names it draws |
|---|---|
| `dialog` | `Close` |
| `button` | `Check`, `Loader`, `Plus` |
| `input` | `Asterisk`, `CaseSensitive`, `ChevronDown`, `ChevronLeft`, `ChevronRight`, `Close`, `Copy`, `Eye`, `EyeOff`, `File`, `Minus`, `Plus`, `Replace` |

They load them by path (`icons/<lucide-name>.svg`) from the application's `AssetSource`, and the
app's `Assets::load` is asked first.

**Decision**: `Assets::load` answers those paths with the codicon of the same meaning (table in
[contracts/icons.md](contracts/icons.md), “Component paths”). No fork of the kit, no patch.
`Assets` stops falling back to `gpui_kit::assets::Assets` for icons: a component path not in the
table is a bug the test of R5 catches, not a silent Lucide icon.

**Risk**: a kit update that draws a new icon would show nothing (no Lucide fallback). The table
is pinned to `gpui-kit` 0.13.0; a kit update must re-check the icon names of `dialog`, `button`
and `input` (as listed above) by hand.

## R4. Per-site choice of codicon

Rule (spec FR-002): the codicon the design draws at that place; else the one VS Code uses for the
same action. The design's own uses (R1, with the label next to each) decide the cases where one
Lucide name had several meanings. The table, by Lucide name and site, is
[contracts/icons.md](contracts/icons.md) “App sites”. Notable decisions:

- Permission modes: Ask → `shield`, Accept edits → `code`, Plan → `checklist` (Main's mode menu).
- Stop (composer, subagents, tasks) → `debug-stop`; the Docker row of Add server → `vm`; npm and
  pip rows → `package` (SettingsMcp).
- Fetch in the Git Graph → `cloud` (“Fetch from remotes”); Fetch in Settings › Git → `repo-fetch`
  (“Fetch from this remote”); Prune → `clear-all`.
- Restart / Reconnect (MCP) → `debug-restart`; language servers in the status bar → `symbol-event`.
- Spinners → `loading` through `widgets::spinning`.
- Workspace row in the quick pick → `root-folder` (VS Code's icon for a workspace root; the design
  does not draw it).
- Dirty dot on an editor tab → `circle-filled` (VS Code's dirty tab).
- Subagent pending → `circle-large`; unknown → `circle-slash` (Subagents board).

## R5. Proving no Lucide icon is left (SC-001, SC-003)

**Decision**: two tests in `coris_ui`:
1. A source test (`assets::tests::no_lucide`) that reads every `.rs` file under
   `crates/coris_ui/src` and `crates/coris/src` and fails on `IconName`, except in `assets.rs`,
   whose table names the kit's icons in order to replace them.
2. An asset test that, for every component path of the table, loads it through `Assets` and gets
   the bytes of the codicon file, and that every `Codicon` variant loads.

**Alternative**: `clippy.toml` `disallowed-types` (rejected: the type lives in `gpui_kit_assets`,
which `coris_ui` does not name, and `gpui_kit::component::IconName` is a second type).

## R6. The Commands button

The design draws it with strokes (`rect 2.5,2.5 11×11 rx 2` and `M9.5 5l-3 6`, 1 px,
`currentColor`). GPUI's SVG renderer draws strokes (the Lucide icons are strokes today).

**Decision**: keep it as `assets/icons/commands.svg`, copied from `Main.dc.html`, reached as
`Codicon::Commands` with a comment that it is the one drawing that is not a codicon (design
README › Icons). Not under `codicons/`, so the CC BY folder holds only Microsoft's files.
