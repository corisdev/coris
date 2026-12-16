# Tasks: Media preview

**Input**: `specs/050-media-preview/` (`spec.md`, `plan.md`). Tests first within each story.

## Core

- [X] T001 `media` tests: kinds by extension in any case and none for others (`.avif`, `.txt`); zoom steps up and down from on-step and between-step scales, `None` at 10 % and 2000 %; `fit_scale` never above 1 and with the margin; `human_size` for B, KiB, MiB (`crates/coris_project/src/media.rs`, `doc.rs`)
- [X] T002 `MediaKind`, `ZOOM_STEPS`, `zoom_in`, `zoom_out`, `clamp_zoom`, `fit_scale`; `human_size` public with bytes

## Markdown (US4)

- [X] T003 [US4] `preview_style` and the base `TextView` in `markdown_preview` (`editor.rs`); window test that links and local images still work
- [X] T004 [US4] Shot of a README with every element, compared with VS Code; tune until SC-003 holds

- [X] T004a [US4] Agent messages in the chat use the preview's tables and inline code (`widgets::markdown_table`, `markdown_inline_code`, `chat.rs`); shot compared

## Images (US1, US2)

- [X] T005 [US1] Window tests: a png opens as an image tab (no binary notice, Save writes nothing); a broken png shows the message and "Open as Text" (`image_view.rs` tests). Not covered by a test: gif and webp (same decoder path), reload on change, the deleted notice
- [X] T006 [US1] `ImageDoc` in `OpenDoc`; `Editors::open` for raster kinds; save, auto save, search skip image docs; disk check re-reads
- [X] T007 [US1] `image_view.rs`: centered image, Fit, checkerboard in the visible tiles, messages
- [X] T008 [US2] Code: click and Alt-click step the zoom around the pointer (`media::zoom_scroll`, unit tested); Cmd/Ctrl wheel and pinch; scroll when larger than the view. Window test covers click steps only; wheel and pinch are checked by hand
- [X] T009 [US2] Window tests and code: status bar size, file size, zoom; the zoom menu sets Fit and a step (`status_bar.rs`, `lib.rs`)

## SVG (US3)

- [X] T010 [US3] Window tests: `.svg` from the Explorer opens rendered with "Show Source"; Cmd Shift V toggles; an unsaved edit shows in the picture; invalid text shows "This SVG could not be drawn."
- [X] T011 [US3] `has_preview`, `PreviewKind`; SVG parse and rasterize at the zoom with the cache and the 8192 cap; image view and status bar for SVG

## Polish

- [X] T012 `docs/ARCHITECTURE.md`; quality gates; shots of a png, an svg and the README
