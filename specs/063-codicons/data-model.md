# Data model: Codicons everywhere

No stored data. One type changes.

## `icons::Codicon` (coris_ui)

- One variant per codicon the app draws, plus `Commands` (the design's own drawing, research R6).
- `name()`: the file name under `assets/icons/codicons/` (or `commands` for the custom one).
- `impl IconNamed`: path `icons/codicons/<name>.svg` (`icons/commands.svg` for `Commands`), so
  kit components accept it.
- Invariant: every variant's file exists and is embedded (compile-time `include_bytes!`); the
  table holds nothing the app does not draw (spec SC-004).

## Component path table (coris_ui `assets.rs`)

- Pairs of (kit icon path, `Codicon`), contracts/icons.md “Component paths”.
- Invariant: covers every icon the used kit components draw (research R3), checked by test.

## Removed

- `assets::ExtraIcons` (the 48 extra Lucide icons) and every `IconName` use in the app.
- `widgets::icon`; its callers use `icons::codicon`.
