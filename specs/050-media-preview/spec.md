# Feature Specification: Media preview

**Feature Branch**: `feat/050-media-preview` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: preview images and SVG like VS Code, and make the Markdown preview easy to read by learning from VS Code's built-in preview. Audio, video and a preview beside the source with scroll sync are out of scope.

**Design reference**: none. `../shoal-design` has no image view and no Markdown preview screen. Layout and colors follow VS Code's built-in Image Preview and Markdown preview, drawn with the One Dark Pro tokens of `crates/coris_ui/src/theme.rs`; the Show Source / Open Preview button is the one Markdown already has (`editor.rs`).

## Clarifications

### Session 2026-12-16

- Q: What does VS Code preview without extensions? → A: images (png, jpg, gif, webp, bmp, ico, avif) in Image Preview; SVG as text, with Image Preview as an option; audio and video in a small player; Markdown rendered in place (Ctrl Shift V) or beside (Ctrl K V). Other binary files show "not displayed … binary" with "Open Anyway".
- Q: Which parts does Coris take? → A: images, SVG and the Markdown look. Audio, video, avif and the side-by-side preview are out of scope.
- Q: SVG: text first, as VS Code? → A: rendered first, as Markdown in Coris: a `.svg` is opened to be seen far more often than edited, and Show Source is one press away.
- Q: Pixel-sharp zoom (VS Code draws zoomed pixels as squares)? → A: not built. The renderer has only smooth scaling; a zoomed image looks soft. Deviation.
- Q: File size units? → A: those Coris already uses for the "too large" message (`812 B`, `48.2 KiB`, `3.1 MiB`), not VS Code's 1000-based ones, so one app shows one kind of unit.
- Q: The chat's tables and inline code are hard to read too? → A: agent messages take the preview's tables (no fill, lines around every cell, semibold header) and inline code (mono 0.9em in `SUCCESS` on `SELECTED`, `057` FR-005); the chat keeps its own size and spacing otherwise.
- Q: A done task in Markdown? → A: stays dimmed, as the renderer draws it; VS Code keeps it in the body color. Deviation.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open an image (Priority: P1)

A user clicks `logo.png` in the Explorer and sees the picture instead of "logo.png is a binary file.".

**Independent Test**: open a png, a jpg, an animated gif and a transparent webp in a window test; each shows the image, the tab is labeled with the file name, nothing can be typed into it.

**Acceptance Scenarios**:

1. **Given** a file ending in `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.tif` or `.tiff` (any letter case), **When** it is opened from the Explorer, Quick Open, the Changes list, a search result or a link in a Markdown preview, **Then** it opens in a tab as an image, centered on the `BACKGROUND` color.
2. **Given** the image is smaller than the view, **Then** it shows at its own size (100%); **given** it is larger, **Then** it is scaled down to fit the view with 16 px around it, keeping its proportions ("Fit"). Resizing the view keeps Fit until the user zooms.
3. **Given** an image with transparent pixels, **Then** a checkerboard of 8 px squares (`#2c313a` and `#21252b`) is drawn behind the image's area only.
4. **Given** an animated gif, **Then** it plays.
5. **Given** the file changes on disk, **Then** the view shows the new picture; **given** it is deleted, **Then** the tab stays, with the last picture and the "Deleted on disk" notice text files have.
6. **Given** a file with an image extension that cannot be decoded, **Then** the view reads "<name> could not be shown as an image." and offers "Open as Text", which opens it as other files are (and so may show the binary file message).
7. The image tab has no unsaved state, no breadcrumb actions besides the path, and no editing keys; Save does nothing.

---

### User Story 2 - Zoom an image (Priority: P1)

**Independent Test**: in a window test, click, Option-click and Cmd-scroll an image and read the zoom in the status bar.

**Acceptance Scenarios**:

1. Zoom steps are 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 150, 200, 300, 500, 700, 1000, 1500 and 2000 %.
2. **Given** an image view, **When** the user clicks the image, **Then** the zoom goes to the next step up from the current scale, keeping the clicked point under the pointer; **When** Alt (Option on macOS) is held, **Then** to the next step down. At 2000 % or 10 % a further click does nothing.
3. **When** the user scrolls with Cmd (Ctrl on Linux) held, or pinches on a trackpad, **Then** the zoom changes smoothly between 10 % and 2000 %, around the pointer.
4. **Given** the image is larger than the view at the current zoom, **Then** it scrolls in both directions with the wheel or trackpad. (VS Code's zoom-in and zoom-out cursors are not built: the renderer has none.)
5. **Given** a file view of an image, **Then** the status bar shows, in place of "Ln, Col": the size "1280 × 720", the file size ("812 B", "48.2 KiB", "3.1 MiB") and the zoom ("Fit" or "150%"). A click on the zoom opens a menu with "Fit" and each step; choosing one sets it.
6. Each image tab keeps its own zoom while it is open; a newly opened image starts at Fit.

---

### User Story 3 - SVG rendered, with its source (Priority: P1)

**Independent Test**: open `logo.svg` from the Explorer; it shows as a picture with "Show Source"; press it, edit a color, press "Open Preview"; the picture shows the new color before saving.

**Acceptance Scenarios**:

1. **Given** a `.svg` file, **When** it is opened where a Markdown file opens rendered (Explorer, Quick Open, links in a preview), **Then** it shows as an image, with Fit, zoom, checkerboard and status bar as in User Stories 1 and 2; **When** it is opened from a search result or to a line, **Then** it shows as text, as Markdown does.
2. The breadcrumb row has the button "Show Source" while it is rendered and "Open Preview" while it is text; Ctrl Shift V (Cmd Shift V on macOS) toggles, as for Markdown.
3. The picture is drawn from the text in the tab, so unsaved edits show; the text is edited, saved and diffed as any text file.
4. **Given** text that is not a valid SVG, **Then** the view reads "This SVG could not be drawn." and keeps "Show Source".
5. An SVG is drawn sharp at every zoom (it is redrawn at the zoom, not scaled up), up to 8192 pixels on its long side; beyond that it is scaled.
6. Nothing inside an SVG is fetched from the network and nothing in it runs (scripts, animations and links are ignored).

---

### User Story 4 - A Markdown preview that reads like VS Code's (Priority: P1)

**Independent Test**: render `README.md` with each element below and compare the screenshot with VS Code's preview of the same file in a dark theme: same spacing rhythm, no black blocks, headings and links distinct.

**Acceptance Scenarios**:

1. Body text: `FOREGROUND` (`#abb2bf`), 14 px Inter, line height 22 px; the column is at most 960 wide, centered, with 26 px on each side (VS Code: `padding: 0 26px`, 14 px / 22 px).
2. Headings: `FOREGROUND_BRIGHT`, semibold; H1 2em, H2 1.5em, H3 1.25em, H4 1em, H5 0.875em, H6 0.85em in `MUTED`. H1 and H2 have a 1 px `BORDER_STRONG` line under them with 0.3em of space above it. A heading has 24 px above it (none when it is first) and 16 px below.
3. Paragraphs, lists, quotes, code blocks and tables are 16 px apart (VS Code: `margin: 0 0 16px`).
4. Lists are compact: items 4 px apart, the bullet or number in `MUTED`, nested lists indented 2em. A done task shows its checked box.
5. Inline code: mono 0.9em on `SELECTED` with a radius of 3 and 1 px × 4 px padding, in `SUCCESS` (`057` FR-005, replacing `FOREGROUND_BRIGHT` on `ELEVATED`, too close to the text and the background).
6. Code blocks: on `SUNKEN` (`#1d1f23`), no border, radius 4, padding 16, mono 13 px / 20 px, highlighted with the same One Dark Pro colors as the editor; the language label stays at the top right in `SUBTLE`.
7. Blockquotes: a 4 px `BORDER_STRONG` bar on the left, `ELEVATED` at 50 % behind, padding 0 16 px, text in `MUTED` (not dimmed further).
8. Tables: transparent background, 1 px `BORDER_STRONG` lines around every cell, cells padded 6 × 13 px, the header row semibold in `FOREGROUND_BRIGHT` with no fill; columns as wide as their content and the table scrolls sideways when wider than the column.
9. Links: `PRIMARY` (`#61afef`), with the renderer's faint hairline underline (VS Code has none).
10. Horizontal rules: 1 px `BORDER_STRONG`, 24 px above and below.
11. Images: at most the column's width, keeping their proportions; local images (also SVG) show as today, remote images are still not fetched.
12. Agent messages in the chat take the same tables (8) and inline code (5); the rest of the chat's Markdown and the welcome screen keep their look (Clarification 2026-12-16).

---

### Edge Cases

- A huge image (for example 20000 × 20000): the tab opens at once, the image appears when decoded, without freezing the window; a file the image decoder rejects is User Story 1 (6).
- An image open in two splits: each split has its own zoom and scroll.
- An image file that is also in Changes: opening it from Changes shows the current image, not a diff (an image diff is out of scope).
- A `.svg` larger than the text size limit of `coris_project` opens rendered only; Show Source then shows the limit message as today.
- Renaming or moving an open image in the Explorer moves its tab as for text files.
- An agent editing a `.svg` follows the text file rules (`agent` hunks, review) in its source view; the rendered view redraws from the text.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Files with the extensions of User Story 1 (1) MUST open as an image view instead of being refused as binary; nothing in the file is executed and only the file itself is read.
- **FR-002**: The image view MUST center the image on `BACKGROUND`, start at Fit (never above 100 %), draw a checkerboard behind its area, play animated gifs and follow changes and deletion on disk.
- **FR-003**: Zoom MUST work by click, Alt-click, Cmd/Ctrl-scroll and pinch with the steps and limits of User Story 2, and the view MUST scroll when the image is larger than it.
- **FR-004**: The status bar MUST show pixel size, file size and zoom for an image view, the zoom opening a menu of Fit and the steps.
- **FR-005**: `.svg` files MUST open rendered where Markdown opens rendered, toggle to source with the Show Source / Open Preview button and Ctrl Shift V, render from the unsaved text, stay sharp at every zoom and fetch nothing.
- **FR-006**: A file that cannot be drawn MUST show a message in place of the image (User Story 1 (6), User Story 3 (4)) and never crash or freeze the window.
- **FR-007**: The Markdown file preview MUST use the sizes, spacing and colors of User Story 4; agent messages MUST use its tables and inline code; the rest of the chat and the welcome Markdown MUST stay as they are.
- **FR-008**: Window tests MUST cover opening each image kind, zoom by click and status bar menu, SVG toggle with an unsaved edit, and an undecodable image; pure tests MUST cover the format detection, the zoom steps and the file-size text.

### Key Entities

- **Image view state** (per tab): the file, its pixel size and byte size once read, the zoom (Fit or a scale), the scroll offset.
- **Preview mode** (existing, per text tab): rendered or text, now for SVG as well as Markdown.

## Success Criteria *(mandatory)*

- **SC-001**: Every listed image kind opens in one action, with no "binary file" message.
- **SC-002**: A 4000 × 3000 png appears within 1 second of opening on a recent laptop, and the window keeps drawing while it loads.
- **SC-003**: Side-by-side screenshots of the same README in Coris and VS Code (dark theme) show the same block order and comparable spacing, with no black table or code background (checked by eye, `docs/DESIGN-SYNC.md` way).
- **SC-004**: An SVG edited in its source shows the change in the rendered view without saving.

## Assumptions

- The image kinds are those the existing renderer can decode; avif is not one of them and stays refused as binary.
- Opening an image needs no trust: reading a picture runs nothing (constitution, repository code is untrusted).
- The `editor.markdown_preview` setting keeps deciding only whether Markdown opens rendered; SVG always opens rendered where Markdown would.

## Out of scope

Audio and video; avif and other formats the renderer cannot decode; Markdown preview beside the source with scroll sync and double-click to source (VS Code's Ctrl K V); math in Markdown (diagrams are drawn since `079-markdown-diagrams`); an image diff in Changes; editing images; pixel-sharp drawing when zoomed (Clarifications).
